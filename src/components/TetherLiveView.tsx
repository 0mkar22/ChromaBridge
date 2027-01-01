import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  AlertTriangle,
  Aperture,
  Camera,
  Check,
  ChevronDown,
  ChevronUp,
  Eye,
  Grid3x3,
  GripHorizontal,
  Lock,
  LockOpen,
  Maximize2,
  Minimize2,
  MoveHorizontal,
  PowerOff,
  Printer,
  Radio,
  RefreshCw,
  RotateCcw,
  RotateCw,
  Save,
  Sparkles,
  SunMedium,
  Trash2,
  Usb,
  ZoomIn,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import { WebGlLutRenderer } from "../lib/webglLutRenderer";
import { LivePrintCluster } from "./LivePrintCluster";
import type {
  Anchor9,
  FineTuneParams,
  LiveFilmstripItem,
  LiveSceneAnalysisPayload,
  OverlayConfig,
  OverlayVisualAssets,
  PreviewLutPayload,
  PrintJobConfig,
  TetherSessionStatus,
} from "../types/chroma";

interface TetherLiveViewProps {
  session: TetherSessionStatus;
  previewLut: PreviewLutPayload | null;
  fineTune: FineTuneParams;
  overlayConfig: OverlayConfig;
  overlayAssets: OverlayVisualAssets;
  liveFilmstrip: LiveFilmstripItem[];
  activeLiveShotIndex: number | null;
  transferringFileName: string | null;
  busyShutter: boolean;
  busyQuickPrinting: boolean;
  quickPrintJob: PrintJobConfig;
  onChangeQuickPrintJob: (next: PrintJobConfig) => void;
  onPreviewLivePrintFile?: (
    job: PrintJobConfig,
    latestShot: LiveFilmstripItem | null,
    liveFrameGetter: () => string | null
  ) => void;
  onOpenLastPrintPreview?: (job: PrintJobConfig) => void;
  onStatusToast?: (msg: string, isError?: boolean) => void;
  liveSceneAnalysis: LiveSceneAnalysisPayload | null;
  autoLightingEnabled: boolean;
  gradeLocked: boolean;
  onToggleAutoLighting: () => void;
  onToggleGradeLocked: () => void;
  onContinuousAnalyzeProbe: (
    probeDataUrl: string,
    resetSmoothing?: boolean
  ) => Promise<void>;
  autoRotate: boolean;
  manualRotationDeg: number;
  onToggleAutoRotate: () => void;
  onRotateStep: (deltaDeg: number) => void;
  onResetManualRotation: () => void;
  isWideLayout: boolean;
  stackedHeight: number;
  isExpanded: boolean;
  onResizeStackedHeight: (nextHeight: number) => void;
  onToggleExpand: () => void;
  onDisconnect: () => void;
  onTriggerShutter: () => void;
  onDirectPrintFromLiveCam: (
    job: PrintJobConfig,
    forceNewCapture: boolean,
    fallbackEvfGetter: () => string | null
  ) => void;
  onSelectLiveShot: (item: LiveFilmstripItem) => void;
  onSaveLiveShot: (item: LiveFilmstripItem) => void;
  onQuickPrintLiveShot: (item: LiveFilmstripItem) => void;
  onClearLiveFilmstrip?: () => void;
  filmstripCollapsed?: boolean;
  onToggleFilmstripCollapsed?: () => void;
  externalHoldBefore?: boolean;
}

function computeAnchorPos(
  canvasW: number,
  canvasH: number,
  itemW: number,
  itemH: number,
  anchor: Anchor9,
  marginPct: number
): { x: number; y: number } {
  const shorter = Math.min(canvasW, canvasH);
  const margin = Math.round(
    shorter * (Math.min(20, Math.max(0, marginPct)) / 100)
  );
  const maxX = Math.max(0, canvasW - itemW);
  const maxY = Math.max(0, canvasH - itemH);

  let x = 0;
  if (
    anchor === "top_left" ||
    anchor === "middle_left" ||
    anchor === "bottom_left"
  ) {
    x = Math.min(margin, maxX);
  } else if (
    anchor === "top_center" ||
    anchor === "center" ||
    anchor === "bottom_center"
  ) {
    x = Math.round(maxX / 2);
  } else {
    x = Math.max(0, maxX - margin);
  }

  let y = 0;
  if (
    anchor === "top_left" ||
    anchor === "top_center" ||
    anchor === "top_right"
  ) {
    y = Math.min(margin, maxY);
  } else if (
    anchor === "middle_left" ||
    anchor === "center" ||
    anchor === "middle_right"
  ) {
    y = Math.round(maxY / 2);
  } else {
    y = Math.max(0, maxY - margin);
  }

  return { x, y };
}

function unpackLiveViewFrame(
  payload: ArrayBuffer | Uint8Array | number[]
): { rotationDeg: number; blob: Blob } {
  const bytes =
    payload instanceof ArrayBuffer
      ? new Uint8Array(payload)
      : payload instanceof Uint8Array
      ? payload
      : new Uint8Array(payload);

  // Check 4-byte `CBL` binary orientation header `[0x43, 0x42, 0x4C, rot_code]`
  if (
    bytes.length > 4 &&
    bytes[0] === 0x43 &&
    bytes[1] === 0x42 &&
    bytes[2] === 0x4c
  ) {
    const code = bytes[3];
    const rotationDeg =
      code === 1 ? 90 : code === 2 ? 180 : code === 3 ? 270 : 0;
    const jpegCopy = new Uint8Array(bytes.length - 4);
    jpegCopy.set(bytes.subarray(4));
    return {
      rotationDeg,
      blob: new Blob([jpegCopy.buffer], { type: "image/jpeg" }),
    };
  }

  const copy = new Uint8Array(bytes.length);
  copy.set(bytes);
  return {
    rotationDeg: 0,
    blob: new Blob([copy.buffer], { type: "image/jpeg" }),
  };
}

export const TetherLiveView: React.FC<TetherLiveViewProps> = ({
  session,
  previewLut,
  fineTune,
  overlayConfig,
  overlayAssets,
  liveFilmstrip,
  activeLiveShotIndex,
  transferringFileName,
  busyShutter,
  busyQuickPrinting,
  quickPrintJob,
  onChangeQuickPrintJob,
  onPreviewLivePrintFile,
  onOpenLastPrintPreview,
  onStatusToast,
  liveSceneAnalysis,
  autoLightingEnabled,
  gradeLocked,
  onToggleAutoLighting,
  onToggleGradeLocked,
  onContinuousAnalyzeProbe,
  autoRotate,
  manualRotationDeg,
  onToggleAutoRotate,
  onRotateStep,
  onResetManualRotation,
  isWideLayout,
  stackedHeight,
  isExpanded,
  onResizeStackedHeight,
  onToggleExpand,
  onDisconnect,
  onTriggerShutter,
  onDirectPrintFromLiveCam,
  onSelectLiveShot,
  onSaveLiveShot,
  onQuickPrintLiveShot,
  onClearLiveFilmstrip,
  filmstripCollapsed = false,
  onToggleFilmstripCollapsed,
  externalHoldBefore = false,
}) => {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const rendererRef = useRef<WebGlLutRenderer | null>(null);

  const splitPosRef = useRef<number>(0.5);
  const holdBeforeRef = useRef<boolean>(false);
  const fineTuneRef = useRef<FineTuneParams>(fineTune);
  const liveGradeRef = useRef<boolean>(true);
  const rawFrameDimsRef = useRef<{ w: number; h: number }>({
    w: 1024,
    h: 680,
  });

  const [sensorRotationDeg, setSensorRotationDeg] = useState<number>(0);
  const autoRotateRef = useRef<boolean>(autoRotate);
  const manualRotationRef = useRef<number>(manualRotationDeg);
  const sensorRotationRef = useRef<number>(sensorRotationDeg);
  autoRotateRef.current = autoRotate;
  manualRotationRef.current = manualRotationDeg;
  sensorRotationRef.current = sensorRotationDeg;

  const effectiveRotationDeg =
    (((autoRotate ? sensorRotationDeg : 0) + manualRotationDeg) % 360 + 360) %
    360;
  const effectiveRotationRef = useRef<number>(effectiveRotationDeg);
  effectiveRotationRef.current = effectiveRotationDeg;

  const decodingRef = useRef<boolean>(false);
  const pendingPacketRef = useRef<{ rotationDeg: number; blob: Blob } | null>(
    null
  );
  const latestEvfBlobRef = useRef<Blob | null>(null);
  const continuousAnalyzeRef = useRef(onContinuousAnalyzeProbe);
  continuousAnalyzeRef.current = onContinuousAnalyzeProbe;
  const receivedFramesRef = useRef<number>(0);
  const fpsWindowFramesRef = useRef<number>(0);
  const fpsWindowStartRef = useRef<number>(performance.now());
  const autoCalibratedRef = useRef<boolean>(false);

  const [hasFirstFrame, setHasFirstFrame] = useState<boolean>(false);
  const [liveFps, setLiveFps] = useState<number>(0);
  const [streamError, setStreamError] = useState<string | null>(null);
  const [retryNonce, setRetryNonce] = useState<number>(0);
  const [frameDims, setFrameDims] = useState<{ w: number; h: number }>({
    w: 1024,
    h: 680,
  });

  const [liveGradeEnabled, setLiveGradeEnabled] = useState<boolean>(true);
  const [showGrid, setShowGrid] = useState<boolean>(false);
  const [zoom2x, setZoom2x] = useState<boolean>(false);
  const [zoomPanPct, setZoomPanPct] = useState<{ x: number; y: number }>({
    x: 0,
    y: 0,
  });
  const [isPanningZoom, setIsPanningZoom] = useState<boolean>(false);
  const panStartRef = useRef<{
    startX: number;
    startY: number;
    origX: number;
    origY: number;
  } | null>(null);

  const [splitPos, setSplitPos] = useState<number>(0.5);
  const [holdBefore, setHoldBefore] = useState<boolean>(false);
  const [isDraggingSplit, setIsDraggingSplit] = useState<boolean>(false);
  const [isResizingStage, setIsResizingStage] = useState<boolean>(false);

  const [viewportBox, setViewportBox] = useState<{
    left: number;
    top: number;
    width: number;
    height: number;
  } | null>(null);

  splitPosRef.current = splitPos;
  holdBeforeRef.current = holdBefore || externalHoldBefore;
  fineTuneRef.current = fineTune;
  liveGradeRef.current = liveGradeEnabled;

  const syncCanvasDimensionsForRotation = useCallback((rotDeg: number) => {
    const raw = rawFrameDimsRef.current;
    if (raw.w <= 0 || raw.h <= 0) return;
    const swapped = rotDeg === 90 || rotDeg === 270;
    const effW = swapped ? raw.h : raw.w;
    const effH = swapped ? raw.w : raw.h;
    if (
      canvasRef.current &&
      (canvasRef.current.width !== effW || canvasRef.current.height !== effH)
    ) {
      canvasRef.current.width = effW;
      canvasRef.current.height = effH;
    }
    setFrameDims((prev) =>
      prev.w === effW && prev.h === effH ? prev : { w: effW, h: effH }
    );
  }, []);

  const renderCurrentTexture = useCallback(() => {
    const r = rendererRef.current;
    if (!r) return;
    r.render(
      liveGradeRef.current ? splitPosRef.current : 1.0,
      !liveGradeRef.current || holdBeforeRef.current,
      fineTuneRef.current,
      false,
      effectiveRotationRef.current
    );
  }, []);

  // Initialize WebGL2 renderer once on the single persistent canvas
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    try {
      const renderer = new WebGlLutRenderer(canvas);
      rendererRef.current = renderer;
      return () => {
        renderer.dispose();
        rendererRef.current = null;
      };
    } catch (err) {
      setStreamError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  // Push latest 17x17x17 3D LUT texture into WebGL2
  useEffect(() => {
    const r = rendererRef.current;
    if (!r) return;
    if (previewLut) {
      r.setLut(previewLut.size, previewLut.data);
    } else {
      r.uploadIdentityLut(17);
    }
    renderCurrentTexture();
  }, [previewLut, renderCurrentTexture]);

  // Re-sync canvas dimensions & re-render immediately when rotation, sliders, or toggles change
  useEffect(() => {
    syncCanvasDimensionsForRotation(effectiveRotationDeg);
    renderCurrentTexture();
  }, [
    effectiveRotationDeg,
    fineTune,
    splitPos,
    holdBefore,
    liveGradeEnabled,
    syncCanvasDimensionsForRotation,
    renderCurrentTexture,
  ]);

  const grabCurrentEvfDataUrl = useCallback((): string | null => {
    const canvas = canvasRef.current;
    if (!canvas || canvas.width <= 0 || canvas.height <= 0) return null;
    const r = rendererRef.current;
    if (!r) return null;
    r.render(
      1.0,
      true,
      fineTuneRef.current,
      false,
      effectiveRotationRef.current
    );
    const dataUrl = canvas.toDataURL("image/jpeg", 0.94);
    renderCurrentTexture();
    return dataUrl;
  }, [renderCurrentTexture]);

  // Offscreen 256px EVF probe (never touches the visible WebGL2 canvas so 15-30 FPS preview never blinks)
  const grabEvfProbe256DataUrl = useCallback(async (): Promise<
    string | null
  > => {
    const blob = latestEvfBlobRef.current;
    if (!blob) return null;
    try {
      const bmp = await createImageBitmap(blob);
      let srcW = bmp.width;
      let srcH = bmp.height;
      const longest = Math.max(srcW, srcH);
      if (longest > 256) {
        const scale = 256 / longest;
        srcW = Math.max(16, Math.round(srcW * scale));
        srcH = Math.max(16, Math.round(srcH * scale));
      }
      const rot = effectiveRotationRef.current;
      const swapped = rot === 90 || rot === 270;
      const outW = swapped ? srcH : srcW;
      const outH = swapped ? srcW : srcH;

      const offscreen = document.createElement("canvas");
      offscreen.width = outW;
      offscreen.height = outH;
      const ctx = offscreen.getContext("2d");
      if (!ctx) {
        bmp.close();
        return null;
      }
      ctx.save();
      ctx.translate(outW * 0.5, outH * 0.5);
      ctx.rotate((rot * Math.PI) / 180);
      ctx.drawImage(bmp, -srcW * 0.5, -srcH * 0.5, srcW, srcH);
      ctx.restore();
      bmp.close();
      return offscreen.toDataURL("image/jpeg", 0.84);
    } catch {
      return null;
    }
  }, []);

  // Subscribe to instant orientation updates from captured USB photos (critical for Sony Alpha bodies)
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    chromaApi
      .onTetherOrientationChanged((deg) => {
        if (disposed) return;
        sensorRotationRef.current = deg;
        setSensorRotationDeg(deg);
        if (autoRotateRef.current && manualRotationRef.current !== 0) {
          onResetManualRotation();
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [onResetManualRotation]);

  // Start binary USB Live View channel (`Channel<InvokeResponseBody::Raw>`) — never restarted on rotation clicks!
  useEffect(() => {
    if (!session.connected || !session.supportsLiveView) {
      return;
    }

    let cancelled = false;
    autoCalibratedRef.current = false;
    receivedFramesRef.current = 0;
    fpsWindowFramesRef.current = 0;
    fpsWindowStartRef.current = performance.now();
    setStreamError(null);

    const processNextPacket = async (pkt: {
      rotationDeg: number;
      blob: Blob;
    }) => {
      decodingRef.current = true;
      try {
        const bitmap = await createImageBitmap(pkt.blob);
        if (cancelled) {
          bitmap.close();
          return;
        }

        rawFrameDimsRef.current = { w: bitmap.width, h: bitmap.height };
        latestEvfBlobRef.current = pkt.blob;
        if (sensorRotationRef.current !== pkt.rotationDeg) {
          sensorRotationRef.current = pkt.rotationDeg;
          setSensorRotationDeg(pkt.rotationDeg);
        }

        const nextEffRot =
          (((autoRotateRef.current ? pkt.rotationDeg : 0) +
            manualRotationRef.current) %
            360 +
            360) %
          360;
        effectiveRotationRef.current = nextEffRot;
        syncCanvasDimensionsForRotation(nextEffRot);

        const r = rendererRef.current;
        if (r) {
          r.setSource(bitmap);
          r.render(
            liveGradeRef.current ? splitPosRef.current : 1.0,
            !liveGradeRef.current || holdBeforeRef.current,
            fineTuneRef.current,
            false,
            nextEffRot
          );
        }
        bitmap.close();

        receivedFramesRef.current += 1;
        if (receivedFramesRef.current === 1) {
          setHasFirstFrame(true);
        }

        // Initial immediate lighting calibration on the 3rd settled EVF frame
        if (!autoCalibratedRef.current && receivedFramesRef.current === 3) {
          autoCalibratedRef.current = true;
          void grabEvfProbe256DataUrl().then((probeUrl) => {
            if (probeUrl && !cancelled) {
              void continuousAnalyzeRef.current(probeUrl, true);
            }
          });
        }

        fpsWindowFramesRef.current += 1;
        const now = performance.now();
        const elapsed = now - fpsWindowStartRef.current;
        if (elapsed >= 950) {
          setLiveFps(Math.round((fpsWindowFramesRef.current * 1000) / elapsed));
          fpsWindowFramesRef.current = 0;
          fpsWindowStartRef.current = now;
        }
      } catch {
        // Ignore transient malformed EVF packet
      } finally {
        decodingRef.current = false;
        const next = pendingPacketRef.current;
        pendingPacketRef.current = null;
        if (next && !cancelled) {
          void processNextPacket(next);
        }
      }
    };

    chromaApi
      .startTetherLiveView((rawPayload) => {
        if (cancelled) return;
        const pkt = unpackLiveViewFrame(rawPayload);
        if (decodingRef.current) {
          pendingPacketRef.current = pkt;
        } else {
          void processNextPacket(pkt);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setStreamError(err instanceof Error ? err.message : String(err));
        }
      });

    return () => {
      cancelled = true;
      pendingPacketRef.current = null;
      latestEvfBlobRef.current = null;
      chromaApi.stopTetherLiveView().catch(() => {});
    };
  }, [
    session.connected,
    session.cameraId,
    session.cameraModel,
    session.supportsLiveView,
    retryNonce,
    syncCanvasDimensionsForRotation,
    grabEvfProbe256DataUrl,
  ]);

  // Continuous Real-Time EVF Scene & Lighting Loop (~550ms throttled, pauses during full-res USB photo transfer)
  useEffect(() => {
    if (
      !session.connected ||
      !session.supportsLiveView ||
      !hasFirstFrame ||
      Boolean(streamError) ||
      Boolean(transferringFileName) ||
      !autoLightingEnabled ||
      gradeLocked
    ) {
      return;
    }

    let cancelled = false;
    let inFlight = false;

    const runEvfLightingTick = async () => {
      if (cancelled || inFlight) return;
      inFlight = true;
      try {
        const probeUrl = await grabEvfProbe256DataUrl();
        if (probeUrl && !cancelled) {
          await continuousAnalyzeRef.current(probeUrl, false);
        }
      } catch {
        // Ignore transient probe errors
      } finally {
        inFlight = false;
      }
    };

    const immediate = setTimeout(() => {
      void runEvfLightingTick();
    }, 160);
    const interval = setInterval(() => {
      void runEvfLightingTick();
    }, 550);

    return () => {
      cancelled = true;
      clearTimeout(immediate);
      clearInterval(interval);
    };
  }, [
    session.connected,
    session.supportsLiveView,
    hasFirstFrame,
    streamError,
    transferringFileName,
    autoLightingEnabled,
    gradeLocked,
    grabEvfProbe256DataUrl,
  ]);

  const syncFittedBox = useCallback(() => {
    const stage = stageRef.current;
    if (!stage || frameDims.w <= 0 || frameDims.h <= 0) return;
    const rect = stage.getBoundingClientRect();
    const availW = Math.max(60, rect.width - 16);
    const availH = Math.max(60, rect.height - 16);
    const aspect = frameDims.w / frameDims.h;

    let drawW = availW;
    let drawH = drawW / aspect;
    if (drawH > availH) {
      drawH = availH;
      drawW = drawH * aspect;
    }
    drawW = Math.round(drawW);
    drawH = Math.round(drawH);

    setViewportBox({
      left: Math.round((rect.width - drawW) * 0.5),
      top: Math.round((rect.height - drawH) * 0.5),
      width: drawW,
      height: drawH,
    });
  }, [frameDims]);

  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const ro = new ResizeObserver(() => syncFittedBox());
    ro.observe(stage);
    syncFittedBox();
    return () => ro.disconnect();
  }, [syncFittedBox]);

  const updateSplitFromClientX = (clientX: number) => {
    if (!viewportBox || !stageRef.current) return;
    const stageLeft = stageRef.current.getBoundingClientRect().left;
    const relX = clientX - (stageLeft + viewportBox.left);
    if (viewportBox.width <= 0) return;
    setSplitPos(Math.min(1, Math.max(0, relX / viewportBox.width)));
  };

  useEffect(() => {
    if (!isDraggingSplit) return;
    const onMove = (e: PointerEvent) => updateSplitFromClientX(e.clientX);
    const onUp = () => setIsDraggingSplit(false);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [isDraggingSplit, viewportBox]);

  // 2x Focus Check drag-to-pan
  useEffect(() => {
    if (!isPanningZoom) return;
    const onMove = (e: PointerEvent) => {
      const st = panStartRef.current;
      if (!st || !viewportBox) return;
      const dxPct =
        ((e.clientX - st.startX) / Math.max(1, viewportBox.width)) * 50;
      const dyPct =
        ((e.clientY - st.startY) / Math.max(1, viewportBox.height)) * 50;
      setZoomPanPct({
        x: Math.min(25, Math.max(-25, st.origX + dxPct)),
        y: Math.min(25, Math.max(-25, st.origY + dyPct)),
      });
    };
    const onUp = () => setIsPanningZoom(false);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [isPanningZoom, viewportBox]);

  useEffect(() => {
    if (!isResizingStage) return;
    const onMove = (e: PointerEvent) => {
      const stage = stageRef.current;
      if (!stage) return;
      const top = stage.getBoundingClientRect().top;
      const maxAllowed = Math.max(260, window.innerHeight - 210);
      onResizeStackedHeight(
        Math.min(maxAllowed, Math.max(220, e.clientY - top))
      );
    };
    const onUp = () => setIsResizingStage(false);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [isResizingStage, onResizeStackedHeight]);

  const overlayGeometry = useMemo(() => {
    if (!viewportBox || !liveGradeEnabled || zoom2x) return null;
    const cw = viewportBox.width;
    const ch = viewportBox.height;
    const shorter = Math.min(cw, ch);
    // Automatically switches between Landscape and Portrait PNG frames when rotated!
    const isLandscape = frameDims.w >= frameDims.h;

    const framePreview = overlayConfig.enableFrame
      ? isLandscape
        ? overlayAssets.landscapeFrame ?? overlayAssets.portraitFrame
        : overlayAssets.portraitFrame ?? overlayAssets.landscapeFrame
      : null;

    let logoBox: {
      dataUrl: string;
      x: number;
      y: number;
      w: number;
      h: number;
      opacity: number;
    } | null = null;
    if (overlayConfig.enableLogo && overlayAssets.logo) {
      const targetMax = Math.max(
        6,
        Math.round(shorter * (overlayConfig.logoScalePct / 100))
      );
      const lw = Math.max(1, overlayAssets.logo.width);
      const lh = Math.max(1, overlayAssets.logo.height);
      const w =
        lw >= lh ? targetMax : Math.max(1, Math.round(targetMax * (lw / lh)));
      const h =
        lw >= lh ? Math.max(1, Math.round(targetMax * (lh / lw))) : targetMax;
      const { x, y } = computeAnchorPos(
        cw,
        ch,
        w,
        h,
        overlayConfig.logoAnchor,
        overlayConfig.logoMarginPct
      );
      logoBox = {
        dataUrl: overlayAssets.logo.dataUrl,
        x,
        y,
        w,
        h,
        opacity: Math.min(1, Math.max(0.1, overlayConfig.logoOpacityPct / 100)),
      };
    }

    let qrBox: { dataUrl: string; x: number; y: number; size: number } | null =
      null;
    if (overlayConfig.enableQr && overlayAssets.qrPreview) {
      const size = Math.max(
        14,
        Math.round(shorter * (overlayConfig.qrSizePct / 100))
      );
      let x = 0;
      let y = 0;
      if (overlayConfig.qrPlacement === "anchor") {
        const pos = computeAnchorPos(
          cw,
          ch,
          size,
          size,
          overlayConfig.qrAnchor,
          overlayConfig.qrMarginPct
        );
        x = pos.x;
        y = pos.y;
      } else {
        const xy =
          !isLandscape && overlayConfig.qrSeparatePortraitXy
            ? overlayConfig.qrPortraitXyPct
            : overlayConfig.qrLandscapeXyPct;
        x = Math.round((xy[0] / 100) * Math.max(0, cw - size));
        y = Math.round((xy[1] / 100) * Math.max(0, ch - size));
      }
      qrBox = {
        dataUrl: overlayAssets.qrPreview.dataUrl,
        x,
        y,
        size,
      };
    }

    if (!framePreview && !logoBox && !qrBox) return null;
    return { framePreview, logoBox, qrBox };
  }, [
    viewportBox,
    liveGradeEnabled,
    zoom2x,
    frameDims,
    overlayConfig,
    overlayAssets,
  ]);

  const fillAvailableSpace = isWideLayout || isExpanded;
  const modelTitle = session.cameraModel ?? "USB Tethered Camera";
  const latestShot = liveFilmstrip[0] ?? null;

  return (
    <section
      className={`bg-[#121212] flex flex-col min-w-0 ${
        fillAvailableSpace
          ? "flex-1 min-h-0 h-full"
          : "border-b border-[#333333] shrink-0"
      }`}
    >
      <div
        ref={stageRef}
        style={
          fillAvailableSpace ? undefined : { height: `${stackedHeight}px` }
        }
        className={`relative flex items-center justify-center w-full p-2 overflow-hidden select-none ${
          fillAvailableSpace ? "flex-1 min-h-0" : ""
        }`}
      >
        {/* Persistent EVF Viewport Frame & Single WebGL2 Canvas (never unmounted so WebGL2 context stays bound!) */}
        <div
          style={
            viewportBox
              ? {
                  width: `${viewportBox.width}px`,
                  height: `${viewportBox.height}px`,
                }
              : { width: "1px", height: "1px" }
          }
          onDoubleClick={() => {
            if (zoom2x) setZoomPanPct({ x: 0, y: 0 });
          }}
          onPointerDown={(e) => {
            if (!hasFirstFrame || streamError) return;
            if (zoom2x) {
              panStartRef.current = {
                startX: e.clientX,
                startY: e.clientY,
                origX: zoomPanPct.x,
                origY: zoomPanPct.y,
              };
              setIsPanningZoom(true);
            } else if (liveGradeEnabled) {
              setIsDraggingSplit(true);
              updateSplitFromClientX(e.clientX);
            }
          }}
          className={`relative overflow-hidden shadow-[0_6px_24px_rgba(0,0,0,0.65)] bg-black ${
            session.supportsLiveView &&
            !streamError &&
            viewportBox &&
            hasFirstFrame
              ? "block"
              : "opacity-0 pointer-events-none absolute"
          } ${
            zoom2x
              ? "cursor-grab active:cursor-grabbing"
              : liveGradeEnabled
              ? "cursor-ew-resize"
              : "cursor-default"
          }`}
        >
          <canvas
            ref={canvasRef}
            style={{
              width: "100%",
              height: "100%",
              transform: zoom2x
                ? `scale(2) translate(${zoomPanPct.x}%, ${zoomPanPct.y}%)`
                : undefined,
              transformOrigin: "center center",
            }}
            className="block w-full h-full"
          />
        </div>

        {/* Post-LUT Frame, Logo & Crisp QR Live Preview */}
        {session.supportsLiveView &&
          hasFirstFrame &&
          !streamError &&
          liveGradeEnabled &&
          !zoom2x &&
          viewportBox &&
          overlayGeometry && (
            <div
              style={{
                left: `${viewportBox.left}px`,
                top: `${viewportBox.top}px`,
                width: `${viewportBox.width}px`,
                height: `${viewportBox.height}px`,
                clipPath: holdBefore
                  ? "inset(0 100% 0 0)"
                  : `inset(0 0 0 ${(splitPos * 100).toFixed(2)}%)`,
              }}
              className="absolute pointer-events-none overflow-hidden"
            >
              {overlayGeometry.framePreview && (
                <img
                  src={overlayGeometry.framePreview.dataUrl}
                  alt="Live Frame"
                  className="absolute inset-0 w-full h-full object-fill"
                />
              )}
              {overlayGeometry.logoBox && (
                <img
                  src={overlayGeometry.logoBox.dataUrl}
                  alt="Live Logo"
                  style={{
                    left: `${overlayGeometry.logoBox.x}px`,
                    top: `${overlayGeometry.logoBox.y}px`,
                    width: `${overlayGeometry.logoBox.w}px`,
                    height: `${overlayGeometry.logoBox.h}px`,
                    opacity: overlayGeometry.logoBox.opacity,
                  }}
                  className="absolute object-contain"
                />
              )}
              {overlayGeometry.qrBox && (
                <img
                  src={overlayGeometry.qrBox.dataUrl}
                  alt="Live QR"
                  style={{
                    left: `${overlayGeometry.qrBox.x}px`,
                    top: `${overlayGeometry.qrBox.y}px`,
                    width: `${overlayGeometry.qrBox.size}px`,
                    height: `${overlayGeometry.qrBox.size}px`,
                    imageRendering: "pixelated",
                  }}
                  className="absolute block"
                />
              )}
            </div>
          )}

        {/* Rule-of-Thirds 3x3 Composition Grid */}
        {hasFirstFrame && !streamError && showGrid && viewportBox && (
          <div
            style={{
              left: `${viewportBox.left}px`,
              top: `${viewportBox.top}px`,
              width: `${viewportBox.width}px`,
              height: `${viewportBox.height}px`,
            }}
            className="absolute pointer-events-none"
          >
            <div className="absolute inset-y-0 left-1/3 w-px bg-white/30" />
            <div className="absolute inset-y-0 left-2/3 w-px bg-white/30" />
            <div className="absolute inset-x-0 top-1/3 h-px bg-white/30" />
            <div className="absolute inset-x-0 top-2/3 h-px bg-white/30" />
          </div>
        )}

        {/* Draggable Before/After Split Divider (1x view with Live Grade ON) */}
        {session.supportsLiveView &&
          hasFirstFrame &&
          !streamError &&
          liveGradeEnabled &&
          !zoom2x &&
          viewportBox &&
          !holdBefore && (
            <div
              style={{
                left: `${viewportBox.left + viewportBox.width * splitPos}px`,
                top: `${viewportBox.top}px`,
                height: `${viewportBox.height}px`,
              }}
              className="absolute w-px bg-white/75 pointer-events-none shadow-[0_0_4px_rgba(0,0,0,0.85)]"
            >
              <div className="absolute top-1/2 -translate-x-1/2 -translate-y-1/2 w-5 h-5 rounded-full bg-[#181818]/90 border border-white/80 flex items-center justify-center text-white shadow-md">
                <MoveHorizontal className="w-3 h-3" />
              </div>
            </div>
          )}

        {/* Waiting for First EVF Frame State */}
        {session.supportsLiveView && !hasFirstFrame && !streamError && (
          <div className="flex flex-col items-center justify-center gap-2 text-center p-4">
            <RefreshCw className="w-5 h-5 text-[#6cb2ff] animate-spin" />
            <p className="text-[12px] font-medium text-[#e6e6e6]">
              Starting USB Live View on {modelTitle}...
            </p>
            <p className="text-[10.5px] text-[#9c9c9c] max-w-[300px]">
              Ensure the lens cap is off and the camera is in Shooting mode.
            </p>
          </div>
        )}

        {/* Generic PTP Tether Ready View */}
        {!session.supportsLiveView && !streamError && (
          <div className="max-w-[370px] bg-[#1c1c1c] border border-[#343434] rounded-md p-4 text-center space-y-2.5">
            <div className="w-9 h-9 rounded-full bg-[#193b2d] border border-[#2b664d] flex items-center justify-center mx-auto text-[#7ee2b8]">
              <Camera className="w-4 h-4" />
            </div>
            <div className="text-[12.5px] font-semibold text-[#ededed]">
              {modelTitle} Connected via USB PTP
            </div>
            <p className="text-[11px] text-[#b0b0b0] leading-relaxed">
              Every photo you click on the camera shutter (or via{" "}
              <strong className="text-[#e5e5e5]">Capture Now</strong> below)
              transfers automatically over USB, grades with your active LUT +
              overlays, and saves to your Output Folder.
            </p>
          </div>
        )}

        {/* Error Card */}
        {streamError && (
          <div className="max-w-[360px] bg-[#24191a] border border-[#612d31] rounded-md p-3.5 text-center space-y-2.5">
            <div className="flex items-center justify-center gap-1.5 text-[#ff9ea3] font-semibold text-[12px]">
              <AlertTriangle className="w-4 h-4 text-[#e34850] shrink-0" />
              <span>USB Live View Interrupted</span>
            </div>
            <p className="text-[11px] text-[#e0c4c6] leading-relaxed">
              {streamError}
            </p>
            <div className="flex items-center justify-center gap-2 pt-1">
              <button
                type="button"
                onClick={() => setRetryNonce((n) => n + 1)}
                className="flex items-center gap-1 px-3 py-1 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white text-[11px] font-medium cursor-pointer"
              >
                <RefreshCw className="w-3 h-3" />
                <span>Retry Live View</span>
              </button>
              <button
                type="button"
                onClick={onDisconnect}
                className="px-3 py-1 rounded bg-[#2e2e2e] hover:bg-[#3a3a3a] border border-[#454545] text-[#dcdcdc] text-[11px] cursor-pointer"
              >
                Disconnect
              </button>
            </div>
          </div>
        )}

        {/* Full-Res USB Transfer Banner */}
        {transferringFileName && (
          <div className="absolute top-10 left-1/2 -translate-x-1/2 flex items-center gap-1.5 px-3 py-1 rounded-full bg-[#15283d]/95 border border-[#2f6399] text-[11px] text-[#cce4ff] shadow-lg pointer-events-none">
            <Radio className="w-3.5 h-3.5 text-[#6cb2ff] animate-spin shrink-0" />
            <span className="font-medium truncate max-w-[260px]">
              Transferring {transferringFileName} over USB...
            </span>
          </div>
        )}

        {/* Top Status Pill & Assist Controls (Including Orientation Auto + 90° Rotate) */}
        {!streamError && (
          <>
            <div className="absolute top-2.5 left-2.5 flex items-center gap-1.5 px-2 py-0.5 rounded bg-[#141414]/92 border border-[#383838] text-[10.5px] text-[#ebebeb] max-w-[46%] pointer-events-none">
              <span className="w-2 h-2 rounded-full bg-[#2d9d78] animate-pulse shrink-0" />
              <Usb className="w-3 h-3 text-[#7ee2b8] shrink-0" />
              <span className="font-semibold text-[#9ef0cc] shrink-0">
                USB PTP
              </span>
              <span className="truncate">{modelTitle}</span>
              {session.supportsLiveView && hasFirstFrame && (
                <span className="text-[#a8a8a8] tabular-nums shrink-0">
                  {frameDims.w}×{frameDims.h}
                  {liveFps > 0 ? ` · ${liveFps}fps` : ""}
                </span>
              )}
            </div>

            {/* Real-Time Scene & Lighting Diagnostic HUD */}
            {session.supportsLiveView && hasFirstFrame && liveSceneAnalysis && (
              <div className="absolute top-9 left-2.5 flex flex-wrap items-center gap-1.5 px-2.5 py-1 rounded bg-[#141414]/90 border border-[#363636] text-[10.5px] text-[#e8e8e8] shadow-[0_4px_14px_rgba(0,0,0,0.5)] max-w-[68%] pointer-events-none z-10">
                <span
                  className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                    gradeLocked
                      ? "bg-[#ffb547]"
                      : autoLightingEnabled
                      ? "bg-[#2d9d78] animate-pulse"
                      : "bg-[#7a7a7a]"
                  }`}
                />
                <span className="font-semibold text-[#9ed0ff]">
                  {liveSceneAnalysis.sceneLighting}
                </span>
                <span className="text-[#666666]">·</span>
                <span className="text-[#dcdcdc] tabular-nums">
                  {liveSceneAnalysis.exposureStatus} (L*{" "}
                  {Math.round(
                    liveSceneAnalysis.diagnostics.brightnessScore ??
                      liveSceneAnalysis.diagnostics.meanLuma
                  )}
                  )
                </span>
                <span className="text-[#666666] hidden sm:inline">·</span>
                <span className="text-[#cfcfcf] tabular-nums hidden sm:inline">
                  WB{" "}
                  {liveSceneAnalysis.diagnostics.neutralCastB >= 0 ? "+" : ""}
                  {Math.round(liveSceneAnalysis.diagnostics.neutralCastB)}b*
                </span>
                <span className="text-[#666666] hidden md:inline">·</span>
                <span className="text-[#cfcfcf] tabular-nums hidden md:inline">
                  Shp{" "}
                  {Math.round(
                    liveSceneAnalysis.diagnostics.sharpnessScore ?? 0
                  )}
                </span>
                {gradeLocked && (
                  <span className="ml-0.5 px-1.5 py-0.5 rounded bg-[#422e14] border border-[#755122] text-[#ffd48a] text-[9.5px] font-semibold">
                    LOCKED
                  </span>
                )}
              </div>
            )}

            <div className="absolute top-2.5 right-2.5 flex items-center gap-1">
              {session.supportsLiveView && (
                <>
                  <button
                    type="button"
                    onClick={() => setLiveGradeEnabled((v) => !v)}
                    title="Toggle between Raw Camera EVF and Real-Time WebGL2 3D LUT + Frame/QR Preview"
                    className={`flex items-center gap-1 px-2 py-0.5 rounded border text-[10.5px] cursor-pointer transition-colors ${
                      liveGradeEnabled
                        ? "bg-[#2680eb] border-[#3892ff] text-white font-medium"
                        : "bg-[#141414]/90 border-[#3a3a3a] text-[#cccccc] hover:border-[#575757]"
                    }`}
                  >
                    <Sparkles className="w-3 h-3" />
                    <span>{liveGradeEnabled ? "Live LUT ON" : "Raw EVF"}</span>
                  </button>

                  {liveGradeEnabled && (
                    <button
                      type="button"
                      onPointerDown={() => setHoldBefore(true)}
                      onPointerUp={() => setHoldBefore(false)}
                      onPointerLeave={() => setHoldBefore(false)}
                      title="Hold to inspect ungraded EVF sensor signal"
                      className={`p-1 rounded border cursor-pointer ${
                        holdBefore
                          ? "bg-[#2680eb] border-[#3892ff] text-white"
                          : "bg-[#141414]/90 border-[#3a3a3a] text-[#d2d2d2]"
                      }`}
                    >
                      <Eye className="w-3.5 h-3.5" />
                    </button>
                  )}

                  {/* Orientation Control: Auto EXIF/PTP/Face sync + instant 90° CCW / CW Portrait rotate */}
                  <div className="flex items-center rounded border border-[#3a3a3a] bg-[#141414]/92 overflow-hidden">
                    <button
                      type="button"
                      onClick={onToggleAutoRotate}
                      title="Auto-rotate viewport upright using camera EXIF/PTP sensor or OS upright-face detection"
                      className={`px-1.5 py-0.5 text-[10px] font-medium tabular-nums cursor-pointer transition-colors ${
                        autoRotate
                          ? "bg-[#2680eb]/30 text-[#92cbff]"
                          : "text-[#a8a8a8] hover:text-[#e2e2e2]"
                      }`}
                    >
                      {autoRotate && sensorRotationDeg !== 0
                        ? `Auto ${sensorRotationDeg}°`
                        : "Auto"}
                    </button>
                    <button
                      type="button"
                      onClick={() => onRotateStep(-90)}
                      title="Rotate Live View 90° counter-clockwise (Grip-Up Portrait)"
                      className="p-1 border-l border-[#343434] text-[#d6d6d6] hover:bg-[#272727] hover:text-white cursor-pointer"
                    >
                      <RotateCcw className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      onClick={() => onRotateStep(90)}
                      title="Rotate Live View 90° clockwise (Grip-Down Portrait)"
                      className="p-1 border-l border-[#343434] text-[#d6d6d6] hover:bg-[#272727] hover:text-white cursor-pointer"
                    >
                      <RotateCw className="w-3 h-3" />
                    </button>
                    {effectiveRotationDeg !== 0 && (
                      <button
                        type="button"
                        onClick={onResetManualRotation}
                        title={`Active rotation: ${effectiveRotationDeg}° (click to reset manual offset to 0°)`}
                        className="px-1.5 py-0.5 border-l border-[#343434] bg-[#2680eb] text-white text-[10px] font-semibold tabular-nums cursor-pointer"
                      >
                        {effectiveRotationDeg}°
                      </button>
                    )}
                  </div>

                  <button
                    type="button"
                    onClick={() => {
                      setZoom2x((z) => {
                        if (z) setZoomPanPct({ x: 0, y: 0 });
                        return !z;
                      });
                    }}
                    title="Toggle 1× / 2× Focus Magnification (drag to pan while at 2×)"
                    className={`flex items-center gap-0.5 px-1.5 py-0.5 rounded border text-[10px] font-semibold tabular-nums cursor-pointer ${
                      zoom2x
                        ? "bg-[#2680eb]/30 border-[#2680eb] text-[#8bc8ff]"
                        : "bg-[#141414]/90 border-[#3a3a3a] text-[#d2d2d2]"
                    }`}
                  >
                    <ZoomIn className="w-3 h-3" />
                    <span>{zoom2x ? "2×" : "1×"}</span>
                  </button>

                  <button
                    type="button"
                    onClick={() => setShowGrid((g) => !g)}
                    title="Toggle Rule-of-Thirds 3×3 grid"
                    className={`p-1 rounded border cursor-pointer ${
                      showGrid
                        ? "bg-[#2680eb]/30 border-[#2680eb] text-[#7cc0ff]"
                        : "bg-[#141414]/90 border-[#3a3a3a] text-[#d2d2d2]"
                    }`}
                  >
                    <Grid3x3 className="w-3.5 h-3.5" />
                  </button>
                </>
              )}

              <button
                type="button"
                onClick={onDisconnect}
                title="Disconnect USB session & unlock physical camera controls"
                className="p-1 rounded bg-[#2d1a1c]/90 hover:bg-[#4a2226] border border-[#612d31] text-[#ff9ea3] cursor-pointer"
              >
                <PowerOff className="w-3.5 h-3.5" />
              </button>

              {!isWideLayout && (
                <button
                  type="button"
                  onClick={onToggleExpand}
                  title={
                    isExpanded
                      ? "Restore controls below Live View"
                      : "Expand Live View viewport"
                  }
                  className="p-1 rounded bg-[#141414]/90 border border-[#3a3a3a] text-[#d2d2d2] cursor-pointer"
                >
                  {isExpanded ? (
                    <Minimize2 className="w-3.5 h-3.5" />
                  ) : (
                    <Maximize2 className="w-3.5 h-3.5" />
                  )}
                </button>
              )}
            </div>

            {/* Enlarged Shoot-Ready Bottom Action Bar (48px-52px height, responsive wrap) */}
            <div className="absolute bottom-3 inset-x-3 flex items-end justify-between gap-2 pointer-events-none z-20">
              <span className="px-2 py-1 rounded bg-[#121212]/88 text-[10.5px] text-[#bdbdbd] border border-[#2f2f2f] hidden xl:inline-block">
                {zoom2x
                  ? "2× Focus Check (Drag to Pan)"
                  : liveGradeEnabled
                  ? "Before"
                  : "Raw Sensor EVF"}
              </span>

              <div className="flex flex-wrap items-center justify-center gap-2.5 sm:gap-3 pointer-events-auto mx-auto max-w-full">
                {session.supportsLiveView && hasFirstFrame && (
                  <div className="flex items-stretch min-h-[48px] sm:min-h-[50px] rounded-full bg-[#181818]/96 border border-[#454545] shadow-[0_8px_24px_rgba(0,0,0,0.62)] overflow-hidden">
                    <button
                      type="button"
                      onClick={onToggleAutoLighting}
                      title="Continuously analyze live camera EVF lighting & scene in real time with flicker-free EMA smoothing"
                      className={`flex items-center gap-2 px-5 py-3 text-[15px] font-semibold leading-none cursor-pointer transition-colors ${
                        autoLightingEnabled && !gradeLocked
                          ? "bg-[#173026] hover:bg-[#1e3d31] text-[#a7f5d0]"
                          : "bg-[#1a1a1a] hover:bg-[#262626] text-[#e0e0e0]"
                      }`}
                    >
                      <span
                        className={`w-2.5 h-2.5 rounded-full shrink-0 ${
                          autoLightingEnabled && !gradeLocked
                            ? "bg-[#2d9d78] animate-pulse"
                            : autoLightingEnabled && gradeLocked
                            ? "bg-[#e68619]"
                            : "bg-[#6e6e6e]"
                        }`}
                      />
                      <SunMedium className="w-[18px] h-[18px] shrink-0" />
                      <span className="whitespace-nowrap">
                        Auto Lighting: {autoLightingEnabled ? "ON" : "OFF"}
                      </span>
                    </button>

                    <button
                      type="button"
                      onClick={onToggleGradeLocked}
                      title={
                        gradeLocked
                          ? "Grade is FROZEN — click to unlock continuous EVF lighting updates"
                          : "Freeze current color grade right before releasing the shutter"
                      }
                      className={`flex items-center gap-1.5 px-4 py-3 text-[14px] font-semibold leading-none border-l border-[#3c3c3c] cursor-pointer transition-colors ${
                        gradeLocked
                          ? "bg-[#3d2a12] hover:bg-[#4d3517] text-[#ffd48a]"
                          : "bg-[#1d1d1d] hover:bg-[#292929] text-[#dcdcdc]"
                      }`}
                    >
                      {gradeLocked ? (
                        <Lock className="w-[18px] h-[18px] text-[#ffb547] shrink-0" />
                      ) : (
                        <LockOpen className="w-[18px] h-[18px] text-[#b8b8b8] shrink-0" />
                      )}
                      <span className="whitespace-nowrap">
                        {gradeLocked ? "Locked" : "Lock"}
                      </span>
                    </button>
                  </div>
                )}

                <button
                  type="button"
                  disabled={busyShutter}
                  onClick={onTriggerShutter}
                  title="Trigger physical camera shutter over USB and auto-import full-res photo"
                  className="min-h-[48px] sm:min-h-[50px] flex items-center gap-2.5 px-6 py-3 rounded-full bg-[#e34850] hover:bg-[#f2555d] active:bg-[#cc3b43] disabled:opacity-50 text-white font-semibold text-[15.5px] leading-none cursor-pointer shadow-[0_8px_24px_rgba(0,0,0,0.62)] transition-all active:scale-[0.98]"
                >
                  <Aperture className="w-5 h-5 shrink-0" />
                  <span className="whitespace-nowrap">
                    {busyShutter ? "Releasing..." : "Capture Now"}
                  </span>
                </button>

                <LivePrintCluster
                  size="lg"
                  printJob={quickPrintJob}
                  onChangePrintJob={onChangeQuickPrintJob}
                  busyPrinting={busyQuickPrinting}
                  disabled={busyShutter}
                  onStatusToast={onStatusToast}
                  onOpenLastPrintPreview={onOpenLastPrintPreview}
                  onPreviewPrintFile={
                    onPreviewLivePrintFile
                      ? (job) =>
                          onPreviewLivePrintFile(
                            job,
                            latestShot,
                            grabCurrentEvfDataUrl
                          )
                      : undefined
                  }
                  buttonLabel={
                    latestShot
                      ? `Print #${String(latestShot.shotIndex).padStart(3, "0")}`
                      : "Print"
                  }
                  buttonTitle={
                    latestShot
                      ? `Immediately print newly captured photo #${String(
                          latestShot.shotIndex
                        ).padStart(3, "0")} (${latestShot.fileName})`
                      : "Capture photo now, grade + composite overlay, save to Output Folder, and print in one click"
                  }
                  onPrint={(job) =>
                    onDirectPrintFromLiveCam(
                      job,
                      !latestShot,
                      grabCurrentEvfDataUrl
                    )
                  }
                  onCaptureAndPrintNew={
                    latestShot
                      ? (job) =>
                          onDirectPrintFromLiveCam(
                            job,
                            true,
                            grabCurrentEvfDataUrl
                          )
                      : undefined
                  }
                />
              </div>

              <span className="px-2 py-1 rounded bg-[#121212]/88 text-[10.5px] text-[#75b8ff] border border-[#2f2f2f] font-medium hidden xl:inline-block">
                {liveGradeEnabled
                  ? previewLut?.gradeTitle ?? "Live LUT"
                  : "Clean EVF"}
              </span>
            </div>
          </>
        )}
      </div>

      {/* Tethered Auto-Imported Shots Filmstrip (Collapsible) */}
      <div className="px-3 py-1.5 bg-[#191919] border-t border-[#2f2f2f] shrink-0 space-y-1.5">
        <div className="flex items-center justify-between text-[10.5px] text-[#a8a8a8]">
          <button
            type="button"
            onClick={onToggleFilmstripCollapsed}
            className="flex items-center gap-1.5 font-medium text-[#dfdfdf] hover:text-white tabular-nums cursor-pointer"
          >
            {filmstripCollapsed ? (
              <ChevronUp className="w-3.5 h-3.5 text-[#9a9a9a]" />
            ) : (
              <ChevronDown className="w-3.5 h-3.5 text-[#9a9a9a]" />
            )}
            <span>Captured Snapshots ({liveFilmstrip.length})</span>
          </button>
          <div className="flex items-center gap-1.5">
            <span className="hidden sm:inline mr-1">
              {liveFilmstrip.length > 0
                ? "Click shot to inspect full-res grade · Printer icon to print"
                : "Next shot: #001 · Press shutter or Space to capture"}
            </span>
            {liveFilmstrip.length > 0 && onClearLiveFilmstrip && (
              <button
                type="button"
                onClick={onClearLiveFilmstrip}
                title="Clear snapshots from this strip (keeps saved files on disk)"
                className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#232323] hover:bg-[#362225] border border-[#353535] hover:border-[#63373d] text-[10px] text-[#d2d2d2] hover:text-[#ffb8be] transition-colors cursor-pointer"
              >
                <Trash2 className="w-2.5 h-2.5" />
                <span>Clear</span>
              </button>
            )}
            {onToggleFilmstripCollapsed && (
              <button
                type="button"
                onClick={onToggleFilmstripCollapsed}
                className="px-1.5 py-0.5 rounded bg-[#232323] hover:bg-[#303030] border border-[#353535] text-[10px] text-[#d2d2d2] cursor-pointer"
              >
                {filmstripCollapsed ? "Show" : "Hide"}
              </button>
            )}
          </div>
        </div>
        {!filmstripCollapsed &&
          (liveFilmstrip.length === 0 ? (
            <div className="py-2 px-2.5 rounded-md bg-[#141416] border border-dashed border-[#2e2e34] flex items-center justify-between gap-2 text-[10.5px] text-[#9696a0]">
              <span>
                No snapshots captured in this event session yet. Press the
                camera shutter or click Capture Now to shoot #001.
              </span>
              <button
                type="button"
                disabled={busyShutter}
                onClick={onTriggerShutter}
                className="px-2.5 py-1 rounded bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-50 text-white text-[10px] font-semibold shrink-0 cursor-pointer"
              >
                Capture #001
              </button>
            </div>
          ) : (
            <div className="flex items-center gap-1.5 overflow-x-auto pb-0.5">
              {liveFilmstrip.map((shot) => {
                const selected = activeLiveShotIndex === shot.shotIndex;
                return (
                  <div
                    key={`${shot.shotIndex}-${shot.sourcePath}`}
                    className={`relative group shrink-0 w-[84px] h-[60px] rounded overflow-hidden border bg-[#111111] ${
                      selected
                        ? "border-[#2680eb] ring-1 ring-[#2680eb]"
                        : "border-[#363636] hover:border-[#555555]"
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => onSelectLiveShot(shot)}
                      title={`#${shot.shotIndex} ${shot.fileName} — click to inspect still`}
                      className="w-full h-full block cursor-pointer"
                    >
                      <img
                        src={shot.thumbDataUrl}
                        alt={shot.fileName}
                        className="w-full h-full object-cover block"
                      />
                    </button>
                    <span className="absolute top-0.5 left-0.5 px-1 rounded-xs bg-black/75 text-[8.5px] text-[#dcdcdc] tabular-nums pointer-events-none">
                      #{String(shot.shotIndex).padStart(3, "0")}
                    </span>
                    {shot.isRaw && (
                      <span className="absolute bottom-0.5 left-0.5 px-1 rounded-xs bg-[#3d2c15]/92 border border-[#704e20] text-[7.5px] font-semibold text-[#f5be7d] pointer-events-none">
                        RAW
                      </span>
                    )}
                    {shot.status === "saved" ? (
                      <span className="absolute bottom-0.5 right-0.5 px-1 py-0.2 rounded-xs bg-[#1e4735]/90 text-[#89f0c2] text-[8px] flex items-center gap-0.5 pointer-events-none">
                        <Check className="w-2.5 h-2.5" />
                        {shot.printed ? "PRT" : "OK"}
                      </span>
                    ) : shot.status === "saving" ? (
                      <span className="absolute bottom-0.5 right-0.5 px-1 py-0.2 rounded-xs bg-[#1c2f47]/90 text-[#9ccaff] text-[8px] pointer-events-none">
                        ...
                      </span>
                    ) : (
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          onSaveLiveShot(shot);
                        }}
                        className="absolute bottom-0.5 right-0.5 px-1 py-0.5 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white text-[8.5px] font-semibold flex items-center gap-0.5 cursor-pointer"
                      >
                        <Save className="w-2.5 h-2.5" />
                        <span>Save</span>
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onQuickPrintLiveShot(shot);
                      }}
                      title={`Print #${shot.shotIndex}`}
                      className="absolute top-0.5 right-0.5 p-1 rounded bg-black/80 hover:bg-[#2680eb] text-[#e6e6e6] hover:text-white cursor-pointer"
                    >
                      <Printer className="w-2.5 h-2.5" />
                    </button>
                  </div>
                );
              })}
            </div>
          ))}
      </div>

      {!isWideLayout && !isExpanded && (
        <div
          onPointerDown={(e) => {
            e.preventDefault();
            setIsResizingStage(true);
          }}
          title="Drag vertically to resize Live View stage"
          className="h-2.5 bg-[#1c1c1c] hover:bg-[#2a2a2a] border-t border-[#2c2c2c] flex items-center justify-center cursor-ns-resize shrink-0 text-[#757575] hover:text-[#bdbdbd]"
        >
          <GripHorizontal className="w-3.5 h-3" />
        </div>
      )}
    </section>
  );
};
