import type { FineTuneParams } from "../types/chroma";

export interface GlCropOverride {
  /** Normalized `[x, y, width, height]` inside post-quarter-turn straightened `[0, 1]^2` space */
  rect: [number, number, number, number];
  /** Horizon straighten angle in degrees (`-15..+15`) */
  straightenDeg: number;
}

const VERTEX_SHADER = `#version 300 es
in vec2 a_pos;
uniform int u_mirror;
uniform int u_rotation;
uniform vec4 u_cropRect;
uniform float u_straightenRad;
uniform float u_straightenScale;
uniform float u_postRotAspect;
out vec2 v_screenUv;
out vec2 v_texUv;

void main() {
  float su = a_pos.x * 0.5 + 0.5;
  float sv = 0.5 - a_pos.y * 0.5;
  v_screenUv = vec2(su, sv);

  float mu = u_mirror == 1 ? (1.0 - su) : su;

  // 1. Map screen UV into normalized crop rectangle [x, y, w, h]
  float cu = u_cropRect.x + mu * u_cropRect.z;
  float cv = u_cropRect.y + sv * u_cropRect.w;

  // 2. Map straightened space back to un-tilted post-quarter-turn space (1:1 with Rust crop.rs)
  if (abs(u_straightenRad) > 0.00001) {
    float du = cu - 0.5;
    float dv = cv - 0.5;
    float cosT = cos(u_straightenRad);
    float sinT = sin(u_straightenRad);
    float a = max(u_postRotAspect, 0.01);
    float s = max(u_straightenScale, 1.0);
    cu = 0.5 + (du * cosT + dv * (1.0 / a) * sinT) / s;
    cv = 0.5 + (-du * a * sinT + dv * cosT) / s;
  }

  // 3. Map post-quarter-turn UV back to source texture UV
  if (u_rotation == 90) {
    v_texUv = vec2(cv, 1.0 - cu);
  } else if (u_rotation == 180) {
    v_texUv = vec2(1.0 - cu, 1.0 - cv);
  } else if (u_rotation == 270) {
    v_texUv = vec2(1.0 - cv, cu);
  } else {
    v_texUv = vec2(cu, cv);
  }

  gl_Position = vec4(a_pos, 0.0, 1.0);
}
`;

// Mirrors Rust `apply_fine_tune_rgb` + `apply_skin_smoothing_f32` + `apply_luminance_unsharp_mask_f32` 1:1
const FRAGMENT_SHADER = `#version 300 es
precision highp float;
precision highp sampler3D;

in vec2 v_screenUv;
in vec2 v_texUv;
out vec4 outColor;

uniform sampler2D u_image;
uniform sampler3D u_lut;
uniform float u_lutSize;
uniform float u_splitPos;
uniform int u_holdBefore;
uniform vec2 u_texelSize;

uniform float u_intensity;
uniform float u_temp;
uniform float u_tint;
uniform float u_brightness;
uniform float u_contrast;
uniform float u_vibrance;
uniform float u_skinSmoothing;
uniform float u_sharpness;
uniform float u_shadowHue;
uniform float u_shadowSat;
uniform float u_highlightHue;
uniform float u_highlightSat;

float srgbToLinearCh(float c) {
  float v = clamp(c, 0.0, 1.0);
  return v <= 0.04045 ? (v / 12.92) : pow((v + 0.055) / 1.055, 2.4);
}

float labF(float t) {
  const float DELTA = 6.0 / 29.0;
  const float DELTA3 = DELTA * DELTA * DELTA;
  return t > DELTA3 ? pow(t, 1.0 / 3.0) : (t / (3.0 * DELTA * DELTA) + 4.0 / 29.0);
}

// Exact GLSL port of Rust srgb_to_lab + skin_tone_weight across Fitzpatrick types I-VI
float skinToneWeight(vec3 rgb) {
  float lr = srgbToLinearCh(rgb.r);
  float lg = srgbToLinearCh(rgb.g);
  float lb = srgbToLinearCh(rgb.b);

  float x = (0.4124564 * lr + 0.3575761 * lg + 0.1804375 * lb) / 0.95047;
  float y = 0.2126729 * lr + 0.7151522 * lg + 0.0721750 * lb;
  float z = (0.0193339 * lr + 0.1191920 * lg + 0.9503041 * lb) / 1.08883;

  float fx = labF(x);
  float fy = labF(y);
  float fz = labF(z);

  float l = clamp(116.0 * fy - 16.0, 0.0, 100.0);
  float a = 500.0 * (fx - fy);
  float bVal = 200.0 * (fy - fz);

  if (l < 16.0 || l > 93.0 || a <= 0.5 || bVal <= 1.0) {
    return 0.0;
  }
  float chroma = sqrt(a * a + bVal * bVal);
  if (chroma < 4.0 || chroma > 54.0) {
    return 0.0;
  }

  float hue = atan(bVal, a);
  float hueDiff = (hue - 0.84) / 0.26;
  float chromaDiff = (chroma - 21.0) / 14.5;

  float lWeight = l < 26.0
    ? clamp((l - 16.0) / 10.0, 0.0, 1.0)
    : (l > 82.0 ? clamp((93.0 - l) / 11.0, 0.0, 1.0) : 1.0);

  float ellipse = exp(-0.5 * (hueDiff * hueDiff + 0.65 * chromaDiff * chromaDiff));
  return clamp(ellipse * lWeight, 0.0, 1.0);
}

vec3 applyFineTune(vec3 baseRgb, vec3 origRgb) {
  vec3 c = clamp(baseRgb, 0.0, 1.0);

  // 1. Temperature & Tint
  float temp = clamp(u_temp / 100.0, -1.0, 1.0) * 0.14;
  float tint = clamp(u_tint / 100.0, -1.0, 1.0) * 0.12;
  c.r += temp + tint * 0.45;
  c.g -= tint * 0.75;
  c.b -= temp - tint * 0.45;

  // 1b. Highlight-shoulder-protected Brightness (-100..100)
  float bright = clamp(u_brightness / 100.0, -1.0, 1.0);
  if (abs(bright) > 0.0001) {
    float gamma = exp(-bright * 0.42);
    vec3 vc = clamp(c, 0.0, 1.0);
    c = clamp(pow(max(vc, vec3(0.00001)), vec3(gamma)) + bright * 0.12 * (1.0 - vc * 0.55), 0.0, 1.0);
  }

  // 2. Midtone-pivoted contrast
  float contrast = clamp(u_contrast / 100.0, -1.0, 1.0);
  float cFactor = 1.0 + contrast * 0.55;
  c = (c - 0.5) * cFactor + 0.5;

  // 3. Shadows / Highlights Split-Tone
  float luma = clamp(dot(c, vec3(0.2126, 0.7152, 0.0722)), 0.0, 1.0);
  float shAmt = clamp(u_shadowSat / 100.0, 0.0, 1.0) * 0.16;
  if (shAmt > 0.0001) {
    float shRad = radians(u_shadowHue);
    float invLuma = 1.0 - luma;
    float shWeight = (invLuma * invLuma) * min(4.0 * luma * invLuma + 0.25, 1.0);
    vec3 shVec = vec3(cos(shRad), cos(shRad - 2.094395), cos(shRad + 2.094395));
    c += shVec * (shAmt * shWeight);
  }

  float hiAmt = clamp(u_highlightSat / 100.0, 0.0, 1.0) * 0.16;
  if (hiAmt > 0.0001) {
    float hiRad = radians(u_highlightHue);
    float hiWeight = (luma * luma) * clamp(1.0 - max(luma - 0.98, 0.0) * 20.0, 0.2, 1.0);
    vec3 hiVec = vec3(cos(hiRad), cos(hiRad - 2.094395), cos(hiRad + 2.094395));
    c += hiVec * (hiAmt * hiWeight);
  }

  // 4. Vibrance
  float vib = clamp(u_vibrance / 100.0, -1.0, 1.0);
  if (abs(vib) > 0.0001) {
    float maxC = max(c.r, max(c.g, c.b));
    float minC = min(c.r, min(c.g, c.b));
    float sat = clamp(maxC - minC, 0.0, 1.0);
    float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
    float boost = vib >= 0.0 ? (1.0 + vib * 0.75 * (1.0 - sat)) : (1.0 + vib * 0.85);
    c = vec3(l) + (c - vec3(l)) * boost;
  }

  c = clamp(c, 0.0, 1.0);
  return mix(origRgb, c, clamp(u_intensity, 0.0, 1.0));
}

vec3 evalGradedRgb(vec2 uv) {
  vec2 clampedUv = clamp(uv, 0.0, 1.0);
  vec3 orig = texture(u_image, clampedUv).rgb;
  float scale = (u_lutSize - 1.0) / u_lutSize;
  float offset = 0.5 / u_lutSize;
  vec3 lutCoord = clamp(orig, 0.0, 1.0) * scale + offset;
  vec3 baseGraded = texture(u_lut, lutCoord).rgb;
  return applyFineTune(baseGraded, orig);
}

float evalGradedLuma(vec2 uv) {
  return dot(evalGradedRgb(uv), vec3(0.2126, 0.7152, 0.0722));
}

void main() {
  if (u_holdBefore == 1 || v_screenUv.x < u_splitPos) {
    vec3 orig = texture(u_image, clamp(v_texUv, 0.0, 1.0)).rgb;
    outColor = vec4(orig, 1.0);
    return;
  }

  vec3 finalRgb = evalGradedRgb(v_texUv);
  float skinW = 0.0;

  // 1. Spatial Post-LUT Skin-Masked Bilateral Surface Smoothing (preserves eyes, hair & eyelashes)
  if (u_skinSmoothing > 0.5 && u_intensity > 0.001) {
    skinW = skinToneWeight(finalRgb);
    if (skinW > 0.02) {
      float smoothNorm = clamp(u_skinSmoothing / 100.0, 0.0, 1.0);
      float sigmaR = 0.042 + 0.022 * smoothNorm;
      float invTwoSigmaR2 = 1.0 / (2.0 * sigmaR * sigmaR);
      float centerY = dot(finalRgb, vec3(0.2126, 0.7152, 0.0722));
      vec2 stepB = u_texelSize * 1.45;

      vec2 offsets[12] = vec2[12](
        vec2(-stepB.x, 0.0), vec2(stepB.x, 0.0), vec2(0.0, -stepB.y), vec2(0.0, stepB.y),
        vec2(-stepB.x, -stepB.y), vec2(stepB.x, -stepB.y), vec2(-stepB.x, stepB.y), vec2(stepB.x, stepB.y),
        vec2(-2.0 * stepB.x, 0.0), vec2(2.0 * stepB.x, 0.0), vec2(0.0, -2.0 * stepB.y), vec2(0.0, 2.0 * stepB.y)
      );
      float spatialW[12] = float[12](
        0.82, 0.82, 0.82, 0.82,
        0.67, 0.67, 0.67, 0.67,
        0.38, 0.38, 0.38, 0.38
      );

      vec3 accRgb = finalRgb;
      float sumW = 1.0;
      for (int i = 0; i < 12; i++) {
        vec3 sRgb = evalGradedRgb(v_texUv + offsets[i]);
        float sY = dot(sRgb, vec3(0.2126, 0.7152, 0.0722));
        float dY = sY - centerY;
        float rangeW = exp(-(dY * dY) * invTwoSigmaR2);
        float wTap = spatialW[i] * rangeW;
        accRgb += sRgb * wTap;
        sumW += wTap;
      }

      float strength = smoothNorm * 0.82 * clamp(u_intensity, 0.0, 1.0);
      float skinMask = clamp(skinW * 1.35, 0.0, 1.0);
      float blend = clamp(strength * skinMask, 0.0, 0.85);
      finalRgb = clamp(mix(finalRgb, accRgb / sumW, blend), 0.0, 1.0);
    }
  }

  // 2. Spatial Post-LUT Luminance Unsharp Mask (3x3 Gaussian-weighted with soft noise coring)
  if (u_sharpness > 0.5 && u_intensity > 0.001) {
    vec2 stepUv = u_texelSize * 1.2;
    float centerY = dot(finalRgb, vec3(0.2126, 0.7152, 0.0722));

    float nY  = evalGradedLuma(v_texUv + vec2(0.0, -stepUv.y));
    float sY  = evalGradedLuma(v_texUv + vec2(0.0,  stepUv.y));
    float wY  = evalGradedLuma(v_texUv + vec2(-stepUv.x, 0.0));
    float eY  = evalGradedLuma(v_texUv + vec2( stepUv.x, 0.0));
    float nwY = evalGradedLuma(v_texUv + vec2(-stepUv.x, -stepUv.y));
    float neY = evalGradedLuma(v_texUv + vec2( stepUv.x, -stepUv.y));
    float swY = evalGradedLuma(v_texUv + vec2(-stepUv.x,  stepUv.y));
    float seY = evalGradedLuma(v_texUv + vec2( stepUv.x,  stepUv.y));

    float blurY = (
      4.0 * centerY +
      2.0 * (nY + sY + wY + eY) +
      1.0 * (nwY + neY + swY + seY)
    ) / 16.0;

    float detail = centerY - blurY;
    float core = smoothstep(0.004, 0.014, abs(detail));
    float amount = clamp(u_sharpness / 100.0, 0.0, 1.0) * 1.35 * clamp(u_intensity, 0.0, 1.0);
    if (skinW > 0.02 && u_skinSmoothing > 0.5) {
      amount *= (1.0 - 0.5 * skinW * clamp(u_skinSmoothing / 100.0, 0.0, 1.0));
    }
    float deltaY = detail * core * amount;
    finalRgb = clamp(finalRgb + vec3(deltaY), 0.0, 1.0);
  }

  outColor = vec4(finalRgb, 1.0);
}
`;

export function computeStraightenAutoScale(
  straightenDeg: number,
  aspectWOverH: number
): number {
  const rad = (straightenDeg * Math.PI) / 180;
  const a = Math.max(0.01, aspectWOverH);
  const maxAspect = Math.max(a, 1 / a);
  return Math.max(1.0, Math.abs(Math.cos(rad)) + Math.abs(Math.sin(rad)) * maxAspect);
}

function extractTexDimensions(source: TexImageSource): { w: number; h: number } {
  if ("videoWidth" in source && source.videoWidth > 0) {
    return { w: source.videoWidth, h: source.videoHeight };
  }
  if ("naturalWidth" in source && source.naturalWidth > 0) {
    return { w: source.naturalWidth, h: source.naturalHeight };
  }
  return {
    w: Math.max(1, Number((source as { width?: number }).width) || 1024),
    h: Math.max(1, Number((source as { height?: number }).height) || 768),
  };
}

export class WebGlLutRenderer {
  private gl: WebGL2RenderingContext;
  private program: WebGLProgram;
  private vao: WebGLVertexArrayObject;
  private imageTex: WebGLTexture;
  private lutTex: WebGLTexture;
  private supportsFloatLinear: boolean;
  private lutSize = 17;
  private hasImage = false;
  private sourceW = 1024;
  private sourceH = 768;
  private uniforms: Record<string, WebGLUniformLocation | null> = {};

  constructor(canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2", {
      alpha: false,
      antialias: false,
      premultipliedAlpha: false,
      preserveDrawingBuffer: true,
    });
    if (!gl) {
      throw new Error("WebGL2 is not available in this WebView.");
    }
    this.gl = gl;
    this.supportsFloatLinear = Boolean(
      gl.getExtension("OES_texture_float_linear")
    );

    this.program = this.createProgram(VERTEX_SHADER, FRAGMENT_SHADER);
    this.vao = this.createFullscreenQuad();
    this.imageTex = this.create2DTexture();
    this.lutTex = this.create3DTexture();
    this.cacheUniforms();
    this.uploadIdentityLut(17);
  }

  private compileShader(type: number, source: string): WebGLShader {
    const { gl } = this;
    const shader = gl.createShader(type);
    if (!shader) throw new Error("Failed allocating WebGL2 shader");
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
      const log = gl.getShaderInfoLog(shader);
      gl.deleteShader(shader);
      throw new Error(`GLSL compile error: ${log}`);
    }
    return shader;
  }

  private createProgram(vsSource: string, fsSource: string): WebGLProgram {
    const { gl } = this;
    const vs = this.compileShader(gl.VERTEX_SHADER, vsSource);
    const fs = this.compileShader(gl.FRAGMENT_SHADER, fsSource);
    const prog = gl.createProgram();
    if (!prog) throw new Error("Failed creating WebGL2 program");
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      const log = gl.getProgramInfoLog(prog);
      gl.deleteProgram(prog);
      throw new Error(`WebGL2 link error: ${log}`);
    }
    return prog;
  }

  private createFullscreenQuad(): WebGLVertexArrayObject {
    const { gl } = this;
    const vao = gl.createVertexArray();
    const vbo = gl.createBuffer();
    if (!vao || !vbo) throw new Error("Failed creating VAO/VBO");
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
    const verts = new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]);
    gl.bufferData(gl.ARRAY_BUFFER, verts, gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(this.program, "a_pos");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    return vao;
  }

  private create2DTexture(): WebGLTexture {
    const { gl } = this;
    const tex = gl.createTexture();
    if (!tex) throw new Error("Failed creating 2D texture");
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    return tex;
  }

  private create3DTexture(): WebGLTexture {
    const { gl } = this;
    const tex = gl.createTexture();
    if (!tex) throw new Error("Failed creating 3D LUT texture");
    gl.bindTexture(gl.TEXTURE_3D, tex);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_R, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    return tex;
  }

  private cacheUniforms(): void {
    const { gl, program } = this;
    const names = [
      "u_image",
      "u_lut",
      "u_lutSize",
      "u_splitPos",
      "u_holdBefore",
      "u_mirror",
      "u_rotation",
      "u_cropRect",
      "u_straightenRad",
      "u_straightenScale",
      "u_postRotAspect",
      "u_texelSize",
      "u_intensity",
      "u_temp",
      "u_tint",
      "u_brightness",
      "u_contrast",
      "u_vibrance",
      "u_skinSmoothing",
      "u_sharpness",
      "u_shadowHue",
      "u_shadowSat",
      "u_highlightHue",
      "u_highlightSat",
    ];
    for (const n of names) {
      this.uniforms[n] = gl.getUniformLocation(program, n);
    }
  }

  public setImage(img: HTMLImageElement): void {
    this.setSource(img);
  }

  public setVideoFrame(video: HTMLVideoElement): void {
    this.setSource(video);
  }

  public setSource(source: TexImageSource): void {
    const { gl } = this;
    const dims = extractTexDimensions(source);
    this.sourceW = Math.max(1, dims.w);
    this.sourceH = Math.max(1, dims.h);

    gl.bindTexture(gl.TEXTURE_2D, this.imageTex);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      source
    );
    this.hasImage = true;
  }

  public uploadIdentityLut(size = 17): void {
    const flat: number[] = [];
    const denom = size - 1;
    for (let b = 0; b < size; b++) {
      for (let g = 0; g < size; g++) {
        for (let r = 0; r < size; r++) {
          flat.push(r / denom, g / denom, b / denom);
        }
      }
    }
    this.setLut(size, flat);
  }

  public setLut(size: number, flatRgb: number[]): void {
    const { gl } = this;
    this.lutSize = size;
    gl.bindTexture(gl.TEXTURE_3D, this.lutTex);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);

    const count = size * size * size;
    const safeUnit = (v: number) =>
      Number.isFinite(v) ? Math.min(1.0, Math.max(0.0, v)) : 0.0;
    if (this.supportsFloatLinear) {
      const rgbaFloat = new Float32Array(count * 4);
      for (let i = 0; i < count; i++) {
        rgbaFloat[i * 4] = safeUnit(flatRgb[i * 3]);
        rgbaFloat[i * 4 + 1] = safeUnit(flatRgb[i * 3 + 1]);
        rgbaFloat[i * 4 + 2] = safeUnit(flatRgb[i * 3 + 2]);
        rgbaFloat[i * 4 + 3] = 1.0;
      }
      gl.texImage3D(
        gl.TEXTURE_3D,
        0,
        gl.RGBA32F,
        size,
        size,
        size,
        0,
        gl.RGBA,
        gl.FLOAT,
        rgbaFloat
      );
    } else {
      const rgba8 = new Uint8Array(count * 4);
      for (let i = 0; i < count; i++) {
        rgba8[i * 4] = Math.min(255, Math.max(0, Math.round(flatRgb[i * 3] * 255)));
        rgba8[i * 4 + 1] = Math.min(
          255,
          Math.max(0, Math.round(flatRgb[i * 3 + 1] * 255))
        );
        rgba8[i * 4 + 2] = Math.min(
          255,
          Math.max(0, Math.round(flatRgb[i * 3 + 2] * 255))
        );
        rgba8[i * 4 + 3] = 255;
      }
      gl.texImage3D(
        gl.TEXTURE_3D,
        0,
        gl.RGBA8,
        size,
        size,
        size,
        0,
        gl.RGBA,
        gl.UNSIGNED_BYTE,
        rgba8
      );
    }
  }

  public render(
    splitPos: number,
    holdBefore: boolean,
    fineTune: FineTuneParams,
    mirror = false,
    rotationDeg = 0,
    cropOverride?: GlCropOverride
  ): void {
    if (!this.hasImage) return;
    const { gl } = this;
    const normRot = ((rotationDeg % 360) + 360) % 360;
    const postRotW = normRot === 90 || normRot === 270 ? this.sourceH : this.sourceW;
    const postRotH = normRot === 90 || normRot === 270 ? this.sourceW : this.sourceH;
    const postRotAspect = postRotW / Math.max(1, postRotH);

    const rect = cropOverride?.rect ?? [0, 0, 1, 1];
    const straightenDeg = cropOverride?.straightenDeg ?? 0;
    const straightenRad = (straightenDeg * Math.PI) / 180;
    const straightenScale = computeStraightenAutoScale(
      straightenDeg,
      postRotAspect
    );

    gl.viewport(0, 0, gl.canvas.width, gl.canvas.height);
    gl.useProgram(this.program);

    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.imageTex);
    gl.uniform1i(this.uniforms.u_image, 0);

    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_3D, this.lutTex);
    gl.uniform1i(this.uniforms.u_lut, 1);

    gl.uniform1f(this.uniforms.u_lutSize, this.lutSize);
    gl.uniform1f(this.uniforms.u_splitPos, splitPos);
    gl.uniform1i(this.uniforms.u_holdBefore, holdBefore ? 1 : 0);
    gl.uniform1i(this.uniforms.u_mirror, mirror ? 1 : 0);
    gl.uniform1i(this.uniforms.u_rotation, normRot);
    gl.uniform4f(
      this.uniforms.u_cropRect,
      rect[0],
      rect[1],
      rect[2],
      rect[3]
    );
    gl.uniform1f(this.uniforms.u_straightenRad, straightenRad);
    gl.uniform1f(this.uniforms.u_straightenScale, straightenScale);
    gl.uniform1f(this.uniforms.u_postRotAspect, postRotAspect);
    gl.uniform2f(
      this.uniforms.u_texelSize,
      1.0 / this.sourceW,
      1.0 / this.sourceH
    );

    gl.uniform1f(this.uniforms.u_intensity, fineTune.intensity);
    gl.uniform1f(this.uniforms.u_temp, fineTune.temperature);
    gl.uniform1f(this.uniforms.u_tint, fineTune.tint);
    gl.uniform1f(this.uniforms.u_brightness, fineTune.brightness ?? 0);
    gl.uniform1f(this.uniforms.u_contrast, fineTune.contrast);
    gl.uniform1f(this.uniforms.u_vibrance, fineTune.vibrance);
    gl.uniform1f(this.uniforms.u_skinSmoothing, fineTune.skinSmoothing ?? 0);
    gl.uniform1f(this.uniforms.u_sharpness, fineTune.sharpness ?? 0);
    gl.uniform1f(this.uniforms.u_shadowHue, fineTune.shadowHue);
    gl.uniform1f(this.uniforms.u_shadowSat, fineTune.shadowSat);
    gl.uniform1f(this.uniforms.u_highlightHue, fineTune.highlightHue);
    gl.uniform1f(this.uniforms.u_highlightSat, fineTune.highlightSat);

    gl.bindVertexArray(this.vao);
    gl.drawArrays(gl.TRIANGLES, 0, 6);
    gl.bindVertexArray(null);
  }

  public dispose(): void {
    const { gl } = this;
    gl.deleteTexture(this.imageTex);
    gl.deleteTexture(this.lutTex);
    gl.deleteVertexArray(this.vao);
    gl.deleteProgram(this.program);
  }
}
