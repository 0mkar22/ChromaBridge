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
  Check,
  ChevronDown,
  ChevronUp,
  Eye,
  FlipHorizontal2,
  Grid3x3,
  GripHorizontal,
  Lock,
  LockOpen,
  Maximize2,
  Minimize2,
  MoveHorizontal,
  PowerOff,
  Printer,
  RefreshCw,
  RotateCcw,
  RotateCw,
  Save,
  Sparkles,
  SunMedium,
  Trash2,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import { WebGlLutRenderer } from "../lib/webglLutRenderer";
import { LivePrintCluster } from "./LivePrintCluster";
import type {
  Anchor9,
  CameraResolutionPreset,
  FineTuneParams,
  LiveFeedSelectionConfig,
  LiveFilmstripItem,
  LiveSceneAnalysisPayload,
  OverlayConfig,
  OverlayVisualAssets,
  PreviewLutPayload,
  PrintJobConfig,
} from "../types/chroma";

interface CameraFeedViewProps {
  selection: LiveFeedSelectionConfig;
  previewLut: PreviewLutPayload | null;
  fineTune: FineTuneParams;
  overlayConfig: OverlayConfig;
  overlayAssets: OverlayVisualAssets;
  liveFilmstrip: LiveFilmstripItem[];
  activeLiveShotIndex: number | null;
  busyCapturing: boolean;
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
  onCaptureSnapshot: (
    fullResDataUrl: string,
    printOverride?: PrintJobConfig | null
  ) => void;
  onDirectPrintLatestShot: (
    shot: LiveFilmstripItem,
    job: PrintJobConfig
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

function formatCameraStreamError(err: unknown, label: string): string {
  const name =
    err && typeof err === "object" && "name" in err
      ? String((err as { name: string }).name)
      : "";
  const msg = err instanceof Error ? err.message : String(err);

  if (name === "NotReadableError" || name === "TrackStartError") {
    return `"${label}" is currently in use by another application (such as Canon EOS Utility, Sony Imaging Edge, Nikon NX Tether, OBS, or Zoom). Close the other app's camera view and click Retry.`;
  }
  if (name === "NotAllowedError" || name === "PermissionDeniedError") {
    return `Camera permission was denied by the OS. Enable Camera access for ChromaBridge in System Privacy & Security settings, then click Retry.`;
  }
  if (name === "NotFoundError" || name === "DevicesNotFoundError") {
    return `"${label}" is no longer connected. Check the USB/HDMI cable or refresh the camera list.`;
  }
  return `Unable to open camera stream (${name || "Error"}): ${msg}`;
}

async function openCameraStreamWithFallback(
  deviceId: string,
  preset: CameraResolutionPreset
): Promise<MediaStream> {
  const exactDevice = deviceId ? { exact: deviceId } : undefined;
  const attempts: MediaTrackConstraints[] = [];

  if (preset === "auto") {
    attempts.push({
      deviceId: exactDevice,
      width: { ideal: 1920 },
      height: { ideal: 1080 },
      frameRate: { ideal: 30 },
    });
  } else if (preset === "1080p") {
    attempts.push({
      deviceId: exactDevice,
      width: { exact: 1920 },
      height: { exact: 1080 },
    });
    attempts.push({
      deviceId: exactDevice,
      width: { ideal: 1920 },
      height: { ideal: 1080 },
    });
  } else if (preset === "720p") {
    attempts.push({
      deviceId: exactDevice,
      width: { exact: 1280 },
      height: { exact: 720 },
    });
    attempts.push({
      deviceId: exactDevice,
      width: { ideal: 1280 },
      height: { ideal: 720 },
    });
  }

  attempts.push(
    exactDevice
      ? { deviceId: exactDevice }
      : (true as unknown as MediaTrackConstraints)
  );

  let lastErr: unknown = null;
  for (const videoConstraint of attempts) {
    try {
      return await navigator.mediaDevices.getUserMedia({
        audio: false,
        video: videoConstraint,
      });
    } catch (err) {
      lastErr = err;
      const errName =
        err && typeof err === "object" && "name" in err
          ? String((err as { name: string }).name)
          : "";
      if (
        errName !== "OverconstrainedError" &&
        errName !== "ConstraintNotSatisfiedError"
      ) {
        throw err;
      }
    }
  }
  throw lastErr ?? new Error("Failed opening camera video stream.");
}

export const CameraFeedView: React.FC<CameraFeedViewProps> = ({
  selection,
  previewLut,
  fineTune,
  overlayConfig,
  overlayAssets,
  liveFilmstrip,
  activeLiveShotIndex,
  busyCapturing,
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
  onCaptureSnapshot,
  onDirectPrintLatestShot,
  onSelectLiveShot,
  onSaveLiveShot,
  onQuickPrintLiveShot,
  onClearLiveFilmstrip,
  filmstripCollapsed = false,
  onToggleFilmstripCollapsed,
  externalHoldBefore = false,
}) => {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const rendererRef = useRef<WebGlLutRenderer | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const rafRef = useRef<number | null>(null);

  const splitPosRef = useRef<number>(0.5);
  const holdBeforeRef = useRef<boolean>(false);
  const fineTuneRef = useRef<FineTuneParams>(fineTune);
  const mirrorRef = useRef<boolean>(false);
  const liveGradeRef = useRef<boolean>(true);
  const continuousAnalyzeRef = useRef(onContinuousAnalyzeProbe);
  continuousAnalyzeRef.current = onContinuousAnalyzeProbe;
  const rawVideoDimsRef = useRef<{ w: number; h: number }>({
    w: 1280,
    h: 720,
  });

  const [detectedAutoRotDeg, setDetectedAutoRotDeg] = useState<number>(0);
  const effectiveRotationDeg =
    (((autoRotate ? detectedAutoRotDeg : 0) + manualRotationDeg) % 360 + 360) %
    360;
  const rotationRef = useRef<number>(effectiveRotationDeg);
  rotationRef.current = effectiveRotationDeg;

  const [connecting, setConnecting] = useState<boolean>(true);
  const [streamError, setStreamError] = useState<string | null>(null);
  const [retryNonce, setRetryNonce] = useState<number>(0);
  const [streamDims, setStreamDims] = useState<{ w: number; h: number }>({
    w: 1280,
    h: 720,
  });

  const [liveGradeEnabled, setLiveGradeEnabled] = useState<boolean>(true);
  const [mirror, setMirror] = useState<boolean>(false);
  const [showGrid, setShowGrid] = useState<boolean>(false);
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
  mirrorRef.current = mirror;
  liveGradeRef.current = liveGradeEnabled;

  const syncRotatedStreamDims = useCallback((rotDeg: number) => {
    const raw = rawVideoDimsRef.current;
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
    setStreamDims((prev) =>
      prev.w === effW && prev.h === effH ? prev : { w: effW, h: effH }
    );
  }, []);

  useEffect(() => {
    syncRotatedStreamDims(effectiveRotationDeg);
  }, [effectiveRotationDeg, syncRotatedStreamDims]);

  const stopActiveTracks = useCallback(() => {
    if (rafRef.current !== null) {
      cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
    }
    if (streamRef.current) {
      for (const track of streamRef.current.getTracks()) {
        try {
          track.onended = null;
          track.stop();
        } catch {
          // ignore
        }
      }
      streamRef.current = null;
    }
    if (videoRef.current) {
      videoRef.current.srcObject = null;
    }
  }, []);

  useEffect(() => {
    const onBeforeUnload = () => stopActiveTracks();
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => {
      window.removeEventListener("beforeunload", onBeforeUnload);
      stopActiveTracks();
    };
  }, [stopActiveTracks]);

  // Initialize WebGL2 renderer once on the persistent canvas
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

  useEffect(() => {
    if (!rendererRef.current) return;
    if (previewLut) {
      rendererRef.current.setLut(previewLut.size, previewLut.data);
    } else {
      rendererRef.current.uploadIdentityLut(17);
    }
  }, [previewLut]);

  const syncFittedBox = useCallback(() => {
    const stage = stageRef.current;
    if (!stage || streamDims.w <= 0 || streamDims.h <= 0) return;
    const rect = stage.getBoundingClientRect();
    const availW = Math.max(60, rect.width - 16);
    const availH = Math.max(60, rect.height - 16);
    const aspect = streamDims.w / streamDims.h;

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
  }, [streamDims]);

  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const ro = new ResizeObserver(() => syncFittedBox());
    ro.observe(stage);
    syncFittedBox();
    return () => ro.disconnect();
  }, [syncFittedBox]);

  // Grabs an upright, rotated (and optionally mirrored) frame from `<video>` so snapshots, saves, and prints match the viewport
  const grabFrameDataUrl = useCallback(
    (maxEdge?: number, respectMirror = false): string | null => {
      const video = videoRef.current;
      if (!video || video.videoWidth <= 0 || video.videoHeight <= 0) {
        return null;
      }
      let srcW = video.videoWidth;
      let srcH = video.videoHeight;
      if (maxEdge && Math.max(srcW, srcH) > maxEdge) {
        const scale = maxEdge / Math.max(srcW, srcH);
        srcW = Math.max(1, Math.round(srcW * scale));
        srcH = Math.max(1, Math.round(srcH * scale));
      }

      const rot = rotationRef.current;
      const swapped = rot === 90 || rot === 270;
      const outW = swapped ? srcH : srcW;
      const outH = swapped ? srcW : srcH;

      const offscreen = document.createElement("canvas");
      offscreen.width = outW;
      offscreen.height = outH;
      const ctx = offscreen.getContext("2d");
      if (!ctx) return null;

      ctx.save();
      if (respectMirror && mirrorRef.current) {
        ctx.translate(outW, 0);
        ctx.scale(-1, 1);
      }
      ctx.translate(outW * 0.5, outH * 0.5);
      ctx.rotate((rot * Math.PI) / 180);
      ctx.drawImage(video, -srcW * 0.5, -srcH * 0.5, srcW, srcH);
      ctx.restore();

      return offscreen.toDataURL("image/jpeg", 0.96);
    },
    []
  );

  // Grabs a tiny unrotated, unmirrored raw sensor probe for OS upright-face auto-rotation detection
  const grabRawSensorProbeDataUrl = useCallback(
    (maxEdge = 320): string | null => {
      const video = videoRef.current;
      if (!video || video.videoWidth <= 0 || video.videoHeight <= 0) {
        return null;
      }
      let w = video.videoWidth;
      let h = video.videoHeight;
      if (Math.max(w, h) > maxEdge) {
        const scale = maxEdge / Math.max(w, h);
        w = Math.max(48, Math.round(w * scale));
        h = Math.max(48, Math.round(h * scale));
      }
      const probe = document.createElement("canvas");
      probe.width = w;
      probe.height = h;
      const ctx = probe.getContext("2d");
      if (!ctx) return null;
      ctx.drawImage(video, 0, 0, w, h);
      return probe.toDataURL("image/jpeg", 0.84);
    },
    []
  );

  useEffect(() => {
    setDetectedAutoRotDeg(0);
  }, [selection.deviceId]);

  // Real-time Auto-Rotation loop (polls OS upright-face orientation detector every 650ms with hysteresis)
  useEffect(() => {
    if (!autoRotate || connecting || Boolean(streamError)) return;

    let cancelled = false;
    let inFlight = false;
    let hasInitialLock = false;
    let pendingCandidate: number | null = null;

    const runProbe = async () => {
      if (cancelled || inFlight) return;
      const probeUrl = grabRawSensorProbeDataUrl(320);
      if (!probeUrl) return;
      inFlight = true;
      try {
        const deg = await chromaApi.detectFrameAutoRotation(probeUrl);
        if (cancelled || deg === null || deg === undefined) return;
        const norm = ((deg % 360) + 360) % 360;

        setDetectedAutoRotDeg((prev) => {
          if (!hasInitialLock) {
            hasInitialLock = true;
            pendingCandidate = null;
            return norm;
          }
          if (norm === prev) {
            pendingCandidate = null;
            return prev;
          }
          if (pendingCandidate === norm) {
            pendingCandidate = null;
            return norm;
          }
          pendingCandidate = norm;
          return prev;
        });
      } catch {
        // Ignore transient probe errors
      } finally {
        inFlight = false;
      }
    };

    const initialTimer = setTimeout(() => {
      void runProbe();
    }, 240);
    const interval = setInterval(() => {
      void runProbe();
    }, 650);

    return () => {
      cancelled = true;
      clearTimeout(initialTimer);
      clearInterval(interval);
    };
  }, [autoRotate, connecting, streamError, grabRawSensorProbeDataUrl]);

  // Continuous Real-Time Scene & Lighting Analyzer (~550ms throttled, single-flight guarded, 256px probe)
  useEffect(() => {
    if (
      connecting ||
      Boolean(streamError) ||
      !autoLightingEnabled ||
      gradeLocked
    ) {
      return;
    }

    let cancelled = false;
    let inFlight = false;

    const runLightingTick = async () => {
      if (cancelled || inFlight) return;
      const probeUrl = grabFrameDataUrl(256, false);
      if (!probeUrl) return;
      inFlight = true;
      try {
        await continuousAnalyzeRef.current(probeUrl, false);
      } catch {
        // Ignore transient probe errors
      } finally {
        inFlight = false;
      }
    };

    const immediate = setTimeout(() => {
      void runLightingTick();
    }, 140);
    const interval = setInterval(() => {
      void runLightingTick();
    }, 550);

    return () => {
      cancelled = true;
      clearTimeout(immediate);
      clearInterval(interval);
    };
  }, [
    connecting,
    streamError,
    autoLightingEnabled,
    gradeLocked,
    grabFrameDataUrl,
  ]);

  // Sidebar "Capture Snapshot" button trigger
  useEffect(() => {
    const onTrigger = () => {
      if (busyCapturing) return;
      const fullUrl = grabFrameDataUrl(undefined, true);
      if (fullUrl) onCaptureSnapshot(fullUrl, null);
    };
    window.addEventListener("cb-trigger-snapshot", onTrigger);
    return () => window.removeEventListener("cb-trigger-snapshot", onTrigger);
  }, [busyCapturing, grabFrameDataUrl, onCaptureSnapshot]);

  // Connect to selected camera & run WebGL2 video frame loop (handles both Clean Feed and Live Grade + Rotation!)
  useEffect(() => {
    let cancelled = false;
    stopActiveTracks();
    setConnecting(true);
    setStreamError(null);

    (async () => {
      try {
        const stream = await openCameraStreamWithFallback(
          selection.deviceId,
          selection.resolution
        );
        if (cancelled) {
          stream.getTracks().forEach((t) => t.stop());
          return;
        }
        streamRef.current = stream;

        const vTrack = stream.getVideoTracks()[0];
        if (vTrack) {
          vTrack.onended = () => {
            if (!cancelled) {
              stopActiveTracks();
              setStreamError(
                `"${selection.deviceLabel}" was unplugged or stopped streaming. Reconnect the camera and click Retry.`
              );
            }
          };
        }

        const video = videoRef.current;
        if (!video) return;
        video.srcObject = stream;
        await video.play();

        if (cancelled) return;
        const vw = video.videoWidth || 1280;
        const vh = video.videoHeight || 720;
        rawVideoDimsRef.current = { w: vw, h: vh };
        syncRotatedStreamDims(rotationRef.current);
        setConnecting(false);

        setTimeout(() => {
          if (cancelled) return;
          const probeUrl = grabFrameDataUrl(256, false);
          if (probeUrl) {
            void continuousAnalyzeRef.current(probeUrl, true);
          }
        }, 280);

        const tick = () => {
          if (cancelled) return;
          const v = videoRef.current;
          const r = rendererRef.current;
          if (
            v &&
            r &&
            v.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA &&
            v.videoWidth > 0
          ) {
            if (
              rawVideoDimsRef.current.w !== v.videoWidth ||
              rawVideoDimsRef.current.h !== v.videoHeight
            ) {
              rawVideoDimsRef.current = { w: v.videoWidth, h: v.videoHeight };
              syncRotatedStreamDims(rotationRef.current);
            }
            r.setVideoFrame(v);
            r.render(
              liveGradeRef.current ? splitPosRef.current : 1.0,
              !liveGradeRef.current || holdBeforeRef.current,
              fineTuneRef.current,
              mirrorRef.current,
              rotationRef.current
            );
          }
          rafRef.current = requestAnimationFrame(tick);
        };
        rafRef.current = requestAnimationFrame(tick);
      } catch (err) {
        if (!cancelled) {
          setConnecting(false);
          setStreamError(formatCameraStreamError(err, selection.deviceLabel));
        }
      }
    })();

    return () => {
      cancelled = true;
      stopActiveTracks();
    };
  }, [
    selection.deviceId,
    selection.deviceLabel,
    selection.resolution,
    retryNonce,
    stopActiveTracks,
    syncRotatedStreamDims,
    grabFrameDataUrl,
  ]);

  const updateSplitFromClientX = (clientX: number) => {
    const el = canvasRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    setSplitPos(Math.min(1, Math.max(0, (clientX - rect.left) / rect.width)));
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
  }, [isDraggingSplit]);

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

  // Live Frame, Logo & Crisp QR Overlay geometry (switches between Landscape and Portrait frames automatically on rotation!)
  const overlayGeometry = useMemo(() => {
    if (!viewportBox || !liveGradeEnabled) return null;
    const cw = viewportBox.width;
    const ch = viewportBox.height;
    const shorter = Math.min(cw, ch);
    const isLandscape = streamDims.w >= streamDims.h;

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
  }, [viewportBox, liveGradeEnabled, streamDims, overlayConfig, overlayAssets]);

  const fillAvailableSpace = isWideLayout || isExpanded;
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
        {/* Hidden HTML5 <video> hardware decoder feeding the persistent WebGL2 canvas */}
        <video ref={videoRef} playsInline muted className="hidden" />

        {/* Real-time 60 FPS WebGL2 Feed Canvas (renders both Live Grade and Clean Feed with GPU rotation & mirror) */}
        <canvas
          ref={canvasRef}
          style={
            viewportBox
              ? {
                  width: `${viewportBox.width}px`,
                  height: `${viewportBox.height}px`,
                }
              : undefined
          }
          onPointerDown={(e) => {
            if (!liveGradeEnabled || connecting || streamError) return;
            setIsDraggingSplit(true);
            updateSplitFromClientX(e.clientX);
          }}
          className={`shadow-[0_6px_24px_rgba(0,0,0,0.6)] bg-black ${
            liveGradeEnabled ? "cursor-ew-resize" : "cursor-default"
          } ${!connecting && !streamError ? "block" : "opacity-0 pointer-events-none absolute"}`}
        />

        {/* Post-LUT PNG Frame, Logo & Crisp QR Live Preview */}
        {!connecting &&
          !streamError &&
          liveGradeEnabled &&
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

        {/* Rule-of-Thirds 3x3 Composition Grid Overlay */}
        {!connecting && !streamError && showGrid && viewportBox && (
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

        {/* Draggable Before/After Split Divider when Live Grade is active */}
        {!connecting &&
          !streamError &&
          liveGradeEnabled &&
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

        {/* Connecting State */}
        {connecting && !streamError && (
          <div className="flex flex-col items-center justify-center gap-2 text-center p-4">
            <RefreshCw className="w-5 h-5 text-[#6cb2ff] animate-spin" />
            <p className="text-[12px] font-medium text-[#e6e6e6]">
              Connecting to {selection.deviceLabel}...
            </p>
          </div>
        )}

        {/* Actionable Error State */}
        {streamError && (
          <div className="max-w-[360px] bg-[#24191a] border border-[#612d31] rounded-md p-3.5 text-center space-y-2.5">
            <div className="flex items-center justify-center gap-1.5 text-[#ff9ea3] font-semibold text-[12px]">
              <AlertTriangle className="w-4 h-4 text-[#e34850] shrink-0" />
              <span>Camera Feed Unavailable</span>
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
                <span>Retry</span>
              </button>
              <button
                type="button"
                onClick={onDisconnect}
                className="px-3 py-1 rounded bg-[#2e2e2e] hover:bg-[#3a3a3a] border border-[#454545] text-[#dcdcdc] text-[11px] cursor-pointer"
              >
                Switch Camera
              </button>
            </div>
          </div>
        )}

        {/* Live Top Controls Bar */}
        {!connecting && !streamError && (
          <>
            {/* Live Status Pill */}
            <div className="absolute top-2.5 left-2.5 flex items-center gap-1.5 px-2 py-0.5 rounded bg-[#141414]/90 border border-[#383838] text-[10.5px] text-[#ebebeb] max-w-[46%] pointer-events-none">
              <span className="w-2 h-2 rounded-full bg-[#e34850] animate-pulse shrink-0" />
              <span className="font-semibold text-[#ff8b90] shrink-0">
                LIVE
              </span>
              <span className="truncate">{selection.deviceLabel}</span>
              <span className="text-[#a8a8a8] tabular-nums shrink-0">
                {streamDims.w}×{streamDims.h}
              </span>
            </div>

            {/* Real-Time Scene & Lighting Diagnostic HUD */}
            {liveSceneAnalysis && (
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

            {/* Live View Helper Buttons (Including Auto + 90° Orientation Control) */}
            <div className="absolute top-2.5 right-2.5 flex items-center gap-1">
              <button
                type="button"
                onClick={() => setLiveGradeEnabled((v) => !v)}
                title="Toggle between Clean Camera Feed and Real-Time WebGL2 3D LUT + Frame/QR Preview"
                className={`flex items-center gap-1 px-2 py-0.5 rounded border text-[10.5px] cursor-pointer transition-colors ${
                  liveGradeEnabled
                    ? "bg-[#2680eb] border-[#3892ff] text-white font-medium"
                    : "bg-[#141414]/90 border-[#3a3a3a] text-[#cccccc] hover:border-[#575757]"
                }`}
              >
                <Sparkles className="w-3 h-3" />
                <span>{liveGradeEnabled ? "Live Grade ON" : "Clean Feed"}</span>
              </button>

              {liveGradeEnabled && (
                <button
                  type="button"
                  onPointerDown={() => setHoldBefore(true)}
                  onPointerUp={() => setHoldBefore(false)}
                  onPointerLeave={() => setHoldBefore(false)}
                  title="Hold to view clean ungraded camera signal"
                  className={`p-1 rounded border cursor-pointer ${
                    holdBefore
                      ? "bg-[#2680eb] border-[#3892ff] text-white"
                      : "bg-[#141414]/90 border-[#3a3a3a] text-[#d2d2d2]"
                  }`}
                >
                  <Eye className="w-3.5 h-3.5" />
                </button>
              )}

              {/* Orientation Control: Auto + 90° CCW / CW Portrait rotate */}
              <div className="flex items-center rounded border border-[#3a3a3a] bg-[#141414]/92 overflow-hidden">
                <button
                  type="button"
                  onClick={onToggleAutoRotate}
                  title="Auto-rotate camera feed upright (detects upright face/subject orientation automatically)"
                  className={`px-1.5 py-0.5 text-[10px] font-medium tabular-nums cursor-pointer transition-colors ${
                    autoRotate
                      ? "bg-[#2680eb]/30 text-[#92cbff]"
                      : "text-[#a8a8a8] hover:text-[#e2e2e2]"
                  }`}
                >
                  {autoRotate && detectedAutoRotDeg !== 0
                    ? `Auto ${detectedAutoRotDeg}°`
                    : "Auto"}
                </button>
                <button
                  type="button"
                  onClick={() => onRotateStep(-90)}
                  title="Rotate camera feed 90° counter-clockwise (Grip-Up Portrait)"
                  className="p-1 border-l border-[#343434] text-[#d6d6d6] hover:bg-[#272727] hover:text-white cursor-pointer"
                >
                  <RotateCcw className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => onRotateStep(90)}
                  title="Rotate camera feed 90° clockwise (Grip-Down Portrait)"
                  className="p-1 border-l border-[#343434] text-[#d6d6d6] hover:bg-[#272727] hover:text-white cursor-pointer"
                >
                  <RotateCw className="w-3 h-3" />
                </button>
                {effectiveRotationDeg !== 0 && (
                  <button
                    type="button"
                    onClick={onResetManualRotation}
                    title={`Active rotation: ${effectiveRotationDeg}° (click to reset to 0°)`}
                    className="px-1.5 py-0.5 border-l border-[#343434] bg-[#2680eb] text-white text-[10px] font-semibold tabular-nums cursor-pointer"
                  >
                    {effectiveRotationDeg}°
                  </button>
                )}
              </div>

              <button
                type="button"
                onClick={() => setMirror((m) => !m)}
                title="Mirror camera feed horizontally (keeps Frame, Logo & QR un-mirrored)"
                className={`p-1 rounded border cursor-pointer ${
                  mirror
                    ? "bg-[#2680eb]/30 border-[#2680eb] text-[#7cc0ff]"
                    : "bg-[#141414]/90 border-[#3a3a3a] text-[#d2d2d2]"
                }`}
              >
                <FlipHorizontal2 className="w-3.5 h-3.5" />
              </button>

              <button
                type="button"
                onClick={() => setShowGrid((g) => !g)}
                title="Toggle Rule-of-Thirds composition grid"
                className={`p-1 rounded border cursor-pointer ${
                  showGrid
                    ? "bg-[#2680eb]/30 border-[#2680eb] text-[#7cc0ff]"
                    : "bg-[#141414]/90 border-[#3a3a3a] text-[#d2d2d2]"
                }`}
              >
                <Grid3x3 className="w-3.5 h-3.5" />
              </button>

              <button
                type="button"
                onClick={onDisconnect}
                title="Disconnect & release camera hardware"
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
                      ? "Restore controls below feed"
                      : "Expand live camera feed"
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
                {liveGradeEnabled ? "Before" : "Clean Stream"}
              </span>

              <div className="flex flex-wrap items-center justify-center gap-2.5 sm:gap-3 pointer-events-auto mx-auto max-w-full">
                {/* Continuous Auto Lighting + Lock Grade Split Pill */}
                <div className="flex items-stretch min-h-[48px] sm:min-h-[50px] rounded-full bg-[#181818]/96 border border-[#454545] shadow-[0_8px_24px_rgba(0,0,0,0.62)] overflow-hidden">
                  <button
                    type="button"
                    onClick={onToggleAutoLighting}
                    title="Continuously analyze live camera lighting & scene in real time with flicker-free EMA smoothing"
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
                        ? "Grade is FROZEN — click to unlock real-time lighting updates"
                        : "Freeze current color grade right before taking a shot"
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

                {/* Primary Capture Snapshot Button */}
                <button
                  type="button"
                  disabled={busyCapturing}
                  onClick={() => {
                    const fullUrl = grabFrameDataUrl(undefined, true);
                    if (fullUrl) onCaptureSnapshot(fullUrl, null);
                  }}
                  className="min-h-[48px] sm:min-h-[50px] flex items-center gap-2.5 px-6 py-3 rounded-full bg-[#e34850] hover:bg-[#f2555d] active:bg-[#cc3b43] disabled:opacity-50 text-white font-semibold text-[15.5px] leading-none cursor-pointer shadow-[0_8px_24px_rgba(0,0,0,0.62)] transition-all active:scale-[0.98]"
                >
                  <Aperture className="w-5 h-5 shrink-0" />
                  <span className="whitespace-nowrap">
                    {busyCapturing ? "Capturing..." : "Capture Snapshot"}
                  </span>
                </button>

                {/* Enlarged Split Direct Print Pill */}
                <LivePrintCluster
                  size="lg"
                  printJob={quickPrintJob}
                  onChangePrintJob={onChangeQuickPrintJob}
                  busyPrinting={busyQuickPrinting || busyCapturing}
                  disabled={busyCapturing}
                  onStatusToast={onStatusToast}
                  onOpenLastPrintPreview={onOpenLastPrintPreview}
                  onPreviewPrintFile={
                    onPreviewLivePrintFile
                      ? (job) =>
                          onPreviewLivePrintFile(job, latestShot, () =>
                            grabFrameDataUrl(undefined, true)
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
                      ? `Immediately print newly captured snapshot #${String(
                          latestShot.shotIndex
                        ).padStart(3, "0")} (${latestShot.fileName})`
                      : "Capture current live frame, grade + composite overlay, save to Output Folder, and print in one click"
                  }
                  onPrint={(job) => {
                    if (latestShot) {
                      onDirectPrintLatestShot(latestShot, job);
                    } else {
                      const fullUrl = grabFrameDataUrl(undefined, true);
                      if (fullUrl) onCaptureSnapshot(fullUrl, job);
                    }
                  }}
                  onCaptureAndPrintNew={
                    latestShot
                      ? (job) => {
                          const fullUrl = grabFrameDataUrl(undefined, true);
                          if (fullUrl) onCaptureSnapshot(fullUrl, job);
                        }
                      : undefined
                  }
                />
              </div>

              <span className="px-2 py-1 rounded bg-[#121212]/88 text-[10.5px] text-[#75b8ff] border border-[#2f2f2f] font-medium hidden xl:inline-block">
                {liveGradeEnabled
                  ? previewLut?.gradeTitle ?? "Live LUT"
                  : `${streamDims.w}p`}
              </span>
            </div>
          </>
        )}
      </div>

      {/* Live Snapshots Filmstrip (Collapsible) */}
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
                ? "Click shot to inspect still · Printer icon to print"
                : "Next shot: #001 · Press Space or Capture Snapshot"}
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
                No snapshots captured in this event session yet. Click Capture
                Snapshot or press Space to capture #001.
              </span>
              <button
                type="button"
                disabled={busyCapturing || connecting || Boolean(streamError)}
                onClick={() => {
                  const fullUrl = grabFrameDataUrl(undefined, true);
                  if (fullUrl) onCaptureSnapshot(fullUrl, null);
                }}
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
                    {shot.status === "saved" ? (
                      <span className="absolute bottom-0.5 right-0.5 px-1 py-0.2 rounded-xs bg-[#1e4735]/90 text-[#89f0c2] text-[8px] flex items-center gap-0.5 pointer-events-none">
                        <Check className="w-2.5 h-2.5" />
                        {shot.printed ? "PRT" : "OK"}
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
          title="Drag vertically to resize live camera stage"
          className="h-2.5 bg-[#1c1c1c] hover:bg-[#2a2a2a] border-t border-[#2c2c2c] flex items-center justify-center cursor-ns-resize shrink-0 text-[#757575] hover:text-[#bdbdbd]"
        >
          <GripHorizontal className="w-3.5 h-3" />
        </div>
      )}
    </section>
  );
};
