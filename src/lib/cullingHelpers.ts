import {
  DEFAULT_CROP_STRAIGHTEN,
  type CropAspectPreset,
  type CropStraightenParams,
  type CullFilterMode,
  type PhotoCullState,
} from "../types/chroma";

export function isIdentityCrop(
  crop: CropStraightenParams | null | undefined
): boolean {
  if (!crop) return true;
  return (
    crop.quarterTurnsCw % 360 === 0 &&
    Math.abs(crop.straightenDeg) < 0.01 &&
    Math.abs(crop.x) < 0.0005 &&
    Math.abs(crop.y) < 0.0005 &&
    Math.abs(crop.width - 1) < 0.0005 &&
    Math.abs(crop.height - 1) < 0.0005
  );
}

export function resolveAspectTargetPhysicalRatio(
  preset: CropAspectPreset,
  landscape: boolean,
  postRotAspect: number
): number | null {
  switch (preset) {
    case "free":
      return null;
    case "original": {
      const hi = Math.max(postRotAspect, 1 / Math.max(0.01, postRotAspect));
      const lo = Math.min(postRotAspect, 1 / Math.max(0.01, postRotAspect));
      return landscape ? hi : lo;
    }
    case "1x1":
      return 1.0;
    case "4x6":
      return landscape ? 6 / 4 : 4 / 6;
    case "5x7":
      return landscape ? 7 / 5 : 5 / 7;
    case "4x5":
      return landscape ? 5 / 4 : 4 / 5;
    case "16x9":
      return landscape ? 16 / 9 : 9 / 16;
  }
}

export function computeCenteredPresetCropBox(
  preset: CropAspectPreset,
  landscape: boolean,
  postRotAspect: number
): Pick<CropStraightenParams, "x" | "y" | "width" | "height"> {
  const targetPhys = resolveAspectTargetPhysicalRatio(
    preset,
    landscape,
    postRotAspect
  );
  if (!targetPhys) {
    return { x: 0, y: 0, width: 1, height: 1 };
  }
  const normRatio = targetPhys / Math.max(0.01, postRotAspect);
  let w = 1.0;
  let h = 1.0;
  if (normRatio >= 1.0) {
    w = 1.0;
    h = Math.min(1.0, Math.max(0.05, 1.0 / normRatio));
  } else {
    h = 1.0;
    w = Math.min(1.0, Math.max(0.05, normRatio));
  }
  return {
    x: (1.0 - w) * 0.5,
    y: (1.0 - h) * 0.5,
    width: w,
    height: h,
  };
}

export function passesCullFilter(
  cull: PhotoCullState | undefined,
  filter: CullFilterMode
): boolean {
  if (filter === "all") return true;
  if (cull?.rejected) return false;
  if (filter === "rated_3_plus") {
    return (cull?.rating ?? 0) >= 3;
  }
  return true;
}

export function defaultCropForImage(
  origWidth: number,
  origHeight: number
): CropStraightenParams {
  return {
    ...DEFAULT_CROP_STRAIGHTEN,
    aspectLandscape: origWidth >= origHeight,
  };
}
