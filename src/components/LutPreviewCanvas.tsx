import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  AlertTriangle,
  ArrowLeftRight,
  Ban,
  Check,
  ChevronDown,
  ChevronUp,
  Cloud,
  CloudOff,
  Crop,
  Eye,
  FolderOpen,
  ImagePlus,
  Loader2,
  Minus,
  MoveHorizontal,
  Plus,
  Printer,
  RefreshCw,
  RotateCcw,
  RotateCw,
  Save,
  Sparkles,
  Star,
  Trash2,
  Video,
  X,
} from "lucide-react";
import {
  computeStraightenAutoScale,
  WebGlLutRenderer,
} from "../lib/webglLutRenderer";
import {
  computeCenteredPresetCropBox,
  isIdentityCrop,
  passesCullFilter,
  resolveAspectTargetPhysicalRatio,
} from "../lib/cullingHelpers";
import { LivePrintCluster } from "./LivePrintCluster";
import {
  DEFAULT_CROP_STRAIGHTEN,
  type Anchor9,
  type BatchFileItem,
  type CropAspectPreset,
  type CropStraightenParams,
  type CullFilterMode,
  type FineTuneParams,
  type GDriveUploadJob,
  type LiveFilmstripItem,
  type LoadedImagePayload,
  type OverlayConfig,
  type OverlayVisualAssets,
  type PhotoCullState,
  type PreviewLutPayload,
  type PrintJobConfig,
} from "../types/chroma";

type CropDragHandle =
  | "move"
  | "nw"
  | "n"
  | "ne"
  | "e"
  | "se"
  | "s"
  | "sw"
  | "w";

const ASPECT_PRESETS: Array<{ key: CropAspectPreset; label: string }> = [
  { key: "free", label: "Free" },
  { key: "original", label: "Original" },
  { key: "4x6", label: "4×6" },
  { key: "5x7", label: "5×7" },
  { key: "1x1", label: "1:1" },
  { key: "4x5", label: "4:5" },
  { key: "16x9", label: "16:9" },
];

interface LutPreviewCanvasProps {
  loadedImage: LoadedImagePayload | null;
  activeSourcePath?: string | null;
  previewLut: PreviewLutPayload | null;
  fineTune: FineTuneParams;
  crop: CropStraightenParams;
  onChangeCrop: (next: CropStraightenParams) => void;
  externalHoldBefore?: boolean;
  zoomCommand?: { seq: number; action: "in" | "out" | "reset" } | null;
  overlayConfig: OverlayConfig;
  overlayAssets: OverlayVisualAssets;
  liveFilmstrip: LiveFilmstripItem[];
  liveActive: boolean;
  activeLiveShotIndex: number | null;
  folderName?: string | null;
  folderItems?: BatchFileItem[];
  folderThumbs?: Record<string, string>;
  photoCullMap: Record<string, PhotoCullState>;
  cullFilter: CullFilterMode;
  onChangeCullFilter: (f: CullFilterMode) => void;
  onSetPhotoRating: (photoKey: string, rating: number) => void;
  onTogglePhotoRejected: (photoKey: string) => void;
  filmstripCollapsed: boolean;
  onToggleFilmstripCollapsed: () => void;
  onSelectFolderItem?: (path: string) => void;
  onClearFolder?: () => void;
  onOpenFolder?: () => void;
  isDragHovering: boolean;
  quickPrintJob?: PrintJobConfig;
  busyQuickPrinting?: boolean;
  onChangeQuickPrintJob?: (next: PrintJobConfig) => void;
  onDirectPrintActiveLiveShot?: (job: PrintJobConfig) => void;
  onPreviewPrintActiveLiveShot?: (job: PrintJobConfig) => void;
  onOpenLastPrintPreview?: (job: PrintJobConfig) => void;
  onStatusToast?: (msg: string, isError?: boolean) => void;
  onBrowseImage: () => void;
  onLoadSampleChart: () => void;
  onSelectLiveShot: (item: LiveFilmstripItem) => void;
  onSaveLiveShot: (item: LiveFilmstripItem) => void;
  onQuickPrintLiveShot: (item: LiveFilmstripItem) => void;
  onClearLiveFilmstrip?: () => void;
  gdriveJobsBySource?: Record<string, GDriveUploadJob>;
  gdrivePendingCount?: number;
  onRetryGDriveUpload?: (jobOrSourceKey: string) => void;
  onRetryAllGDriveUploads?: () => void;
  onReturnToLiveView?: () => void;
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

export const LutPreviewCanvas: React.FC<LutPreviewCanvasProps> = ({
  loadedImage,
  activeSourcePath = null,
  previewLut,
  fineTune,
  crop,
  onChangeCrop,
  externalHoldBefore = false,
  zoomCommand = null,
  overlayConfig,
  overlayAssets,
  liveFilmstrip,
  liveActive,
  activeLiveShotIndex,
  folderName = null,
  folderItems = [],
  folderThumbs = {},
  photoCullMap,
  cullFilter,
  onChangeCullFilter,
  onSetPhotoRating,
  onTogglePhotoRejected,
  filmstripCollapsed,
  onToggleFilmstripCollapsed,
  onSelectFolderItem,
  onClearFolder,
  onOpenFolder,
  isDragHovering,
  quickPrintJob,
  busyQuickPrinting = false,
  onChangeQuickPrintJob,
  onDirectPrintActiveLiveShot,
  onPreviewPrintActiveLiveShot,
  onOpenLastPrintPreview,
  onStatusToast,
  onBrowseImage,
  onLoadSampleChart,
  onSelectLiveShot,
  onSaveLiveShot,
  onQuickPrintLiveShot,
  onClearLiveFilmstrip,
  gdriveJobsBySource = {},
  gdrivePendingCount = 0,
  onRetryGDriveUpload,
  onRetryAllGDriveUploads,
  onReturnToLiveView,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const rendererRef = useRef<WebGlLutRenderer | null>(null);

  const [splitPos, setSplitPos] = useState<number>(0.5);
  const [isDraggingSplit, setIsDraggingSplit] = useState<boolean>(false);
  const [filmstripSource, setFilmstripSource] = useState<"live" | "folder">(
    "folder"
  );
  const [holdBefore, setHoldBefore] = useState<boolean>(false);
  const [webglError, setWebglError] = useState<string | null>(null);
  const [imageReadySeq, setImageReadySeq] = useState<number>(0);
  const [fittedSize, setFittedSize] = useState<{
    width: number;
    height: number;
  } | null>(null);
  const [stageDims, setStageDims] = useState<{
    width: number;
    height: number;
  }>({ width: 600, height: 400 });

  // Interactive Crop & Straighten state
  const [cropEditing, setCropEditing] = useState<boolean>(false);
  const [activeCropDrag, setActiveCropDrag] = useState<CropDragHandle | null>(
    null
  );
  const [draggingStraighten, setDraggingStraighten] = useState<boolean>(false);
  const cropDragStartRef = useRef<{
    handle: CropDragHandle;
    startClientX: number;
    startClientY: number;
    startCrop: CropStraightenParams;
  } | null>(null);

  // Main Frame Zoom & Pan state (`zoom === 1.0` => Fit)
  const [zoom, setZoom] = useState<number>(1.0);
  const [pan, setPan] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
  const [isPanning, setIsPanning] = useState<boolean>(false);

  const zoomRef = useRef<number>(zoom);
  const panRef = useRef<{ x: number; y: number }>(pan);
  zoomRef.current = zoom;
  panRef.current = pan;

  const panStartRef = useRef<{
    startX: number;
    startY: number;
    origX: number;
    origY: number;
  } | null>(null);

  const effectiveHoldBefore = holdBefore || externalHoldBefore;

  // Post-quarter-turn proxy & original dimensions
  const postRotDims = useMemo(() => {
    if (!loadedImage) {
      return {
        proxyW: 1024,
        proxyH: 768,
        origW: 1024,
        origH: 768,
        aspect: 4 / 3,
      };
    }
    const swapped =
      crop.quarterTurnsCw % 360 === 90 || crop.quarterTurnsCw % 360 === 270;
    const proxyW = swapped ? loadedImage.proxyHeight : loadedImage.proxyWidth;
    const proxyH = swapped ? loadedImage.proxyWidth : loadedImage.proxyHeight;
    const origW = swapped ? loadedImage.origHeight : loadedImage.origWidth;
    const origH = swapped ? loadedImage.origWidth : loadedImage.origHeight;
    return {
      proxyW,
      proxyH,
      origW,
      origH,
      aspect: proxyW / Math.max(1, proxyH),
    };
  }, [loadedImage, crop.quarterTurnsCw]);

  const effectiveCroppedOrigDims = useMemo(() => {
    const scale = computeStraightenAutoScale(
      crop.straightenDeg,
      postRotDims.aspect
    );
    const w = Math.max(
      1,
      Math.round((postRotDims.origW * crop.width) / scale)
    );
    const h = Math.max(
      1,
      Math.round((postRotDims.origH * crop.height) / scale)
    );
    return { width: w, height: h };
  }, [postRotDims, crop.width, crop.height, crop.straightenDeg]);

  // Display aspect ratio: full post-rot aspect while editing crop, cropped aspect when committed
  const stageDisplayAspect = useMemo(() => {
    if (cropEditing) {
      return postRotDims.aspect;
    }
    return (
      (postRotDims.proxyW * crop.width) /
      Math.max(1, postRotDims.proxyH * crop.height)
    );
  }, [cropEditing, postRotDims, crop.width, crop.height]);

  const zoom100Ratio = useMemo(() => {
    if (!loadedImage || !fittedSize || fittedSize.width <= 0) return 2.0;
    const activeTexW = postRotDims.proxyW * (cropEditing ? 1 : crop.width);
    const rawRatio = activeTexW / fittedSize.width;
    return rawRatio > 1.08 ? rawRatio : 1.0;
  }, [loadedImage, fittedSize, postRotDims.proxyW, cropEditing, crop.width]);

  const maxZoom = useMemo(
    () => Math.max(4.0, zoom100Ratio * 4.0),
    [zoom100Ratio]
  );

  const clampPan = useCallback(
    (
      rawX: number,
      rawY: number,
      targetZoom: number,
      fitOverride?: { width: number; height: number } | null,
      stageOverride?: { width: number; height: number }
    ): { x: number; y: number } => {
      if (targetZoom <= 1.005) {
        return { x: 0, y: 0 };
      }
      const fit = fitOverride ?? fittedSize;
      const stg = stageOverride ?? stageDims;
      if (!fit) return { x: 0, y: 0 };

      const availW = Math.max(40, stg.width - 20);
      const availH = Math.max(40, stg.height - 20);
      const maxX = Math.max(0, (fit.width * targetZoom - availW) * 0.5 + 20);
      const maxY = Math.max(0, (fit.height * targetZoom - availH) * 0.5 + 20);

      return {
        x: Math.min(maxX, Math.max(-maxX, rawX)),
        y: Math.min(maxY, Math.max(-maxY, rawY)),
      };
    },
    [fittedSize, stageDims]
  );

  const resetZoomToFit = useCallback(() => {
    setZoom(1.0);
    setPan({ x: 0, y: 0 });
  }, []);

  const applyZoomAnchoredAt = useCallback(
    (nextZoomRaw: number, anchorOffsetX = 0, anchorOffsetY = 0) => {
      const clampedZoom =
        nextZoomRaw < 1.02
          ? 1.0
          : Math.min(maxZoom, Math.max(1.0, nextZoomRaw));
      const prevZoom = zoomRef.current;
      const prevPan = panRef.current;

      if (clampedZoom <= 1.005) {
        setZoom(1.0);
        setPan({ x: 0, y: 0 });
        return;
      }

      const ratio = clampedZoom / Math.max(0.01, prevZoom);
      const rawX = anchorOffsetX - (anchorOffsetX - prevPan.x) * ratio;
      const rawY = anchorOffsetY - (anchorOffsetY - prevPan.y) * ratio;
      setZoom(clampedZoom);
      setPan(clampPan(rawX, rawY, clampedZoom));
    },
    [maxZoom, clampPan]
  );

  // Imperative zoom triggers from global `+` / `-` / `0` keyboard shortcuts
  useEffect(() => {
    if (!zoomCommand || cropEditing) return;
    if (zoomCommand.action === "in") {
      applyZoomAnchoredAt(zoomRef.current * 1.35);
    } else if (zoomCommand.action === "out") {
      applyZoomAnchoredAt(zoomRef.current / 1.35);
    } else {
      resetZoomToFit();
    }
  }, [zoomCommand?.seq]);

  // Reset zoom & exit crop editing when a different photo is loaded
  const photoIdentityKey = loadedImage
    ? `${loadedImage.sourcePath ?? ""}::${loadedImage.sourceLabel}::${loadedImage.origWidth}x${loadedImage.origHeight}`
    : "";
  useEffect(() => {
    resetZoomToFit();
    setCropEditing(false);
  }, [photoIdentityKey, resetZoomToFit]);

  const syncCanvasOverlayBounds = useCallback(() => {
    const stage = stageRef.current;
    if (!stage || !loadedImage) {
      setFittedSize(null);
      return;
    }
    const sRect = stage.getBoundingClientRect();
    const stg = { width: sRect.width, height: sRect.height };
    setStageDims(stg);

    // Reserve extra bottom clearance while Crop toolbar is open
    const bottomReserve = cropEditing ? 110 : 20;
    const availW = Math.max(60, sRect.width - 24);
    const availH = Math.max(60, sRect.height - bottomReserve);

    let drawW = availW;
    let drawH = drawW / Math.max(0.05, stageDisplayAspect);
    if (drawH > availH) {
      drawH = availH;
      drawW = drawH * stageDisplayAspect;
    }
    drawW = Math.max(40, Math.round(drawW));
    drawH = Math.max(40, Math.round(drawH));

    const nextFit = { width: drawW, height: drawH };
    setFittedSize(nextFit);
    setPan((prev) => clampPan(prev.x, prev.y, zoomRef.current, nextFit, stg));
  }, [loadedImage, stageDisplayAspect, cropEditing, clampPan]);

  useEffect(() => {
    syncCanvasOverlayBounds();
  }, [syncCanvasOverlayBounds]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    try {
      const renderer = new WebGlLutRenderer(canvas);
      rendererRef.current = renderer;
      setWebglError(null);
      return () => {
        renderer.dispose();
        rendererRef.current = null;
      };
    } catch (err) {
      setWebglError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const ro = new ResizeObserver(() => syncCanvasOverlayBounds());
    ro.observe(stage);
    return () => ro.disconnect();
  }, [syncCanvasOverlayBounds]);

  // Cursor-centered mouse wheel & trackpad pinch zoom (paused while Crop handles are open)
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage || !loadedImage || cropEditing) return;

    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const rect = stage.getBoundingClientRect();
      const cx = e.clientX - (rect.left + rect.width * 0.5);
      const cy = e.clientY - (rect.top + rect.height * 0.5);
      const sensitivity = e.ctrlKey ? 0.0075 : 0.0018;
      const factor = Math.exp(-e.deltaY * sensitivity);
      applyZoomAnchoredAt(zoomRef.current * factor, cx, cy);
    };

    stage.addEventListener("wheel", onWheel, { passive: false });
    return () => stage.removeEventListener("wheel", onWheel);
  }, [loadedImage, cropEditing, applyZoomAnchoredAt]);

  useEffect(() => {
    if (!loadedImage || !rendererRef.current || !canvasRef.current) return;
    let cancelled = false;
    const img = new Image();
    img.onload = () => {
      if (cancelled || !rendererRef.current || !canvasRef.current) return;
      rendererRef.current.setImage(img);
      setImageReadySeq((s) => s + 1);
      requestAnimationFrame(() => syncCanvasOverlayBounds());
    };
    img.src = loadedImage.proxyDataUrl;
    return () => {
      cancelled = true;
    };
  }, [loadedImage, syncCanvasOverlayBounds]);

  // Sync WebGL2 drawingBuffer dimensions to post-rotation & crop proportions so pixels stay sharp
  useEffect(() => {
    if (!canvasRef.current || !loadedImage) return;
    const wFrac = cropEditing ? 1 : crop.width;
    const hFrac = cropEditing ? 1 : crop.height;
    const targetW = Math.max(64, Math.round(postRotDims.proxyW * wFrac));
    const targetH = Math.max(64, Math.round(postRotDims.proxyH * hFrac));
    if (
      canvasRef.current.width !== targetW ||
      canvasRef.current.height !== targetH
    ) {
      canvasRef.current.width = targetW;
      canvasRef.current.height = targetH;
    }
  }, [
    loadedImage,
    postRotDims.proxyW,
    postRotDims.proxyH,
    crop.width,
    crop.height,
    cropEditing,
    imageReadySeq,
  ]);

  const glCropOverride = useMemo(
    () => ({
      rect: (cropEditing
        ? [0, 0, 1, 1]
        : [crop.x, crop.y, crop.width, crop.height]) as [
        number,
        number,
        number,
        number,
      ],
      straightenDeg: crop.straightenDeg,
    }),
    [cropEditing, crop.x, crop.y, crop.width, crop.height, crop.straightenDeg]
  );

  useEffect(() => {
    if (!rendererRef.current) return;
    if (previewLut) {
      rendererRef.current.setLut(previewLut.size, previewLut.data);
    } else {
      rendererRef.current.uploadIdentityLut(17);
    }
    rendererRef.current.render(
      cropEditing ? 0.0 : splitPos,
      effectiveHoldBefore,
      fineTune,
      false,
      crop.quarterTurnsCw,
      glCropOverride
    );
  }, [previewLut, imageReadySeq]);

  useEffect(() => {
    if (!rendererRef.current || !loadedImage) return;
    rendererRef.current.render(
      cropEditing ? 0.0 : splitPos,
      effectiveHoldBefore,
      fineTune,
      false,
      crop.quarterTurnsCw,
      glCropOverride
    );
  }, [
    splitPos,
    effectiveHoldBefore,
    fineTune,
    loadedImage,
    imageReadySeq,
    crop.quarterTurnsCw,
    glCropOverride,
    cropEditing,
  ]);

  const updateSplitFromClientX = useCallback((clientX: number) => {
    const el = canvasRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    const norm = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    setSplitPos(norm);
  }, []);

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
  }, [isDraggingSplit, updateSplitFromClientX]);

  // Clamped drag-to-pan when zoomed in
  useEffect(() => {
    if (!isPanning) return;
    const onMove = (e: PointerEvent) => {
      const st = panStartRef.current;
      if (!st) return;
      const dx = e.clientX - st.startX;
      const dy = e.clientY - st.startY;
      setPan(clampPan(st.origX + dx, st.origY + dy, zoomRef.current));
    };
    const onUp = () => {
      setIsPanning(false);
      panStartRef.current = null;
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [isPanning, clampPan]);

  // Interactive Crop Box Dragging & Handle Resizing (with locked aspect-ratio support)
  useEffect(() => {
    if (!activeCropDrag || !fittedSize) return;
    const fitW = Math.max(1, fittedSize.width);
    const fitH = Math.max(1, fittedSize.height);

    const onMove = (e: PointerEvent) => {
      const st = cropDragStartRef.current;
      if (!st) return;
      const dx = (e.clientX - st.startClientX) / fitW;
      const dy = (e.clientY - st.startClientY) / fitH;
      const s = st.startCrop;
      const minEdge = 0.08;

      if (st.handle === "move") {
        const nx = Math.min(1 - s.width, Math.max(0, s.x + dx));
        const ny = Math.min(1 - s.height, Math.max(0, s.y + dy));
        onChangeCrop({ ...s, x: nx, y: ny });
        return;
      }

      let left = s.x;
      let right = s.x + s.width;
      let top = s.y;
      let bottom = s.y + s.height;

      if (st.handle.includes("w")) {
        left = Math.min(right - minEdge, Math.max(0, left + dx));
      }
      if (st.handle.includes("e")) {
        right = Math.max(left + minEdge, Math.min(1, right + dx));
      }
      if (st.handle.includes("n")) {
        top = Math.min(bottom - minEdge, Math.max(0, top + dy));
      }
      if (st.handle.includes("s")) {
        bottom = Math.max(top + minEdge, Math.min(1, bottom + dy));
      }

      let newW = right - left;
      let newH = bottom - top;

      const targetPhys = resolveAspectTargetPhysicalRatio(
        s.aspectPreset,
        s.aspectLandscape,
        postRotDims.aspect
      );
      if (targetPhys) {
        const normRatio = targetPhys / Math.max(0.01, postRotDims.aspect);
        if (st.handle === "n" || st.handle === "s") {
          newW = newH * normRatio;
          const cx = (left + right) * 0.5;
          left = cx - newW * 0.5;
          right = cx + newW * 0.5;
        } else {
          newH = newW / normRatio;
          if (st.handle === "e" || st.handle === "w") {
            const cy = (top + bottom) * 0.5;
            top = cy - newH * 0.5;
            bottom = cy + newH * 0.5;
          } else if (st.handle.includes("n")) {
            top = bottom - newH;
          } else {
            bottom = top + newH;
          }
        }

        // Clamp locked-aspect box inside [0, 1]^2 without breaking ratio
        if (newW > 1.0) {
          newW = 1.0;
          newH = newW / normRatio;
        }
        if (newH > 1.0) {
          newH = 1.0;
          newW = newH * normRatio;
        }
        if (newW < minEdge) {
          newW = minEdge;
          newH = newW / normRatio;
        }
        if (newH < minEdge) {
          newH = minEdge;
          newW = newH * normRatio;
        }
        const clampedX = Math.min(1 - newW, Math.max(0, left));
        const clampedY = Math.min(1 - newH, Math.max(0, top));
        onChangeCrop({
          ...s,
          x: clampedX,
          y: clampedY,
          width: newW,
          height: newH,
        });
        return;
      }

      onChangeCrop({
        ...s,
        x: left,
        y: top,
        width: newW,
        height: newH,
      });
    };

    const onUp = () => {
      setActiveCropDrag(null);
      cropDragStartRef.current = null;
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [activeCropDrag, fittedSize, postRotDims.aspect, onChangeCrop]);

  const startCropDrag = (
    handle: CropDragHandle,
    e: React.PointerEvent<HTMLElement>
  ) => {
    e.stopPropagation();
    e.preventDefault();
    cropDragStartRef.current = {
      handle,
      startClientX: e.clientX,
      startClientY: e.clientY,
      startCrop: crop,
    };
    setActiveCropDrag(handle);
  };

  const handleSelectAspectPreset = (preset: CropAspectPreset) => {
    if (preset === "free") {
      onChangeCrop({ ...crop, aspectPreset: "free" });
      return;
    }
    const defaultLandscape =
      preset === "original" ? postRotDims.aspect >= 1 : crop.aspectLandscape;
    const box = computeCenteredPresetCropBox(
      preset,
      defaultLandscape,
      postRotDims.aspect
    );
    onChangeCrop({
      ...crop,
      ...box,
      aspectPreset: preset,
      aspectLandscape: defaultLandscape,
    });
  };

  const handleFlipCropOrientation = () => {
    if (crop.aspectPreset === "free" || crop.aspectPreset === "1x1") return;
    const nextLandscape = !crop.aspectLandscape;
    const box = computeCenteredPresetCropBox(
      crop.aspectPreset,
      nextLandscape,
      postRotDims.aspect
    );
    onChangeCrop({
      ...crop,
      ...box,
      aspectLandscape: nextLandscape,
    });
  };

  const handleRotate90Cw = () => {
    const nextQt = (crop.quarterTurnsCw + 90) % 360;
    const nextPostRotAspect =
      postRotDims.aspect > 0 ? 1 / postRotDims.aspect : 1;
    if (crop.aspectPreset !== "free") {
      const nextLandscape =
        crop.aspectPreset === "original"
          ? nextPostRotAspect >= 1
          : !crop.aspectLandscape;
      const box = computeCenteredPresetCropBox(
        crop.aspectPreset,
        nextLandscape,
        nextPostRotAspect
      );
      onChangeCrop({
        ...crop,
        ...box,
        quarterTurnsCw: nextQt,
        aspectLandscape: nextLandscape,
      });
    } else {
      onChangeCrop({
        ...crop,
        quarterTurnsCw: nextQt,
      });
    }
  };

  const handleDoubleClickImage = (e: React.MouseEvent) => {
    if (!loadedImage || !stageRef.current || cropEditing) return;
    if (zoom > 1.01) {
      resetZoomToFit();
      return;
    }
    const rect = stageRef.current.getBoundingClientRect();
    const cx = e.clientX - (rect.left + rect.width * 0.5);
    const cy = e.clientY - (rect.top + rect.height * 0.5);
    const target1to1 = zoom100Ratio > 1.08 ? zoom100Ratio : 2.0;
    applyZoomAnchoredAt(target1to1, cx, cy);
  };

  const zoomDisplayLabel = useMemo(() => {
    if (zoom <= 1.005) return "Fit";
    const pct = Math.round((zoom / zoom100Ratio) * 100);
    return `${pct}%`;
  }, [zoom, zoom100Ratio]);

  // Compute exact pixel-identical Frame, Logo, and QR geometry inside local `fittedSize` space (hidden while editing crop)
  const overlayGeometry = useMemo(() => {
    if (!loadedImage || !fittedSize || cropEditing) return null;
    const cw = fittedSize.width;
    const ch = fittedSize.height;
    const shorter = Math.min(cw, ch);
    const isLandscape =
      effectiveCroppedOrigDims.width >= effectiveCroppedOrigDims.height;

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
    loadedImage,
    fittedSize,
    cropEditing,
    effectiveCroppedOrigDims.width,
    effectiveCroppedOrigDims.height,
    overlayConfig,
    overlayAssets,
  ]);

  const hasLiveStrip = liveActive || liveFilmstrip.length > 0;
  const hasFolderStrip = folderItems.length > 0;
  const showBottomStrip = hasLiveStrip || hasFolderStrip;
  const effectiveStripMode: "live" | "folder" =
    hasLiveStrip && hasFolderStrip
      ? filmstripSource
      : hasLiveStrip
      ? "live"
      : "folder";
  const isZoomed = zoom > 1.005;
  const cropIsModified = !isIdentityCrop(crop);
  const activePhotoCullKey =
    activeSourcePath ?? loadedImage?.sourcePath ?? loadedImage?.sourceLabel ?? "";
  const activePhotoCull = activePhotoCullKey
    ? photoCullMap[activePhotoCullKey]
    : undefined;

  useEffect(() => {
    if (liveActive || liveFilmstrip.length > 0) {
      setFilmstripSource("live");
    } else if (folderItems.length > 0) {
      setFilmstripSource("folder");
    }
  }, [liveActive, liveFilmstrip.length, folderItems.length]);

  const filteredLiveFilmstrip = useMemo(
    () =>
      liveFilmstrip.filter((shot) =>
        passesCullFilter(photoCullMap[shot.sourcePath], cullFilter)
      ),
    [liveFilmstrip, photoCullMap, cullFilter]
  );

  const filteredFolderItems = useMemo(
    () =>
      folderItems.filter((item) =>
        passesCullFilter(photoCullMap[item.path], cullFilter)
      ),
    [folderItems, photoCullMap, cullFilter]
  );

  const showRuleOfThirdsGrid =
    cropEditing && (Boolean(activeCropDrag) || draggingStraighten);

  return (
    <section className="bg-[#141414] flex flex-col min-w-0 flex-1 min-h-0 h-full">
      <div
        ref={stageRef}
        className={`relative flex items-center justify-center w-full p-3 overflow-hidden select-none transition-colors flex-1 min-h-0 ${
          cropEditing ? "pb-24" : ""
        } ${
          isDragHovering
            ? "bg-[#2680eb]/10 ring-2 ring-inset ring-[#2680eb]"
            : ""
        }`}
      >
        {/* Unified Zoom & Pan Stage Wrapper */}
        <div
          style={
            fittedSize
              ? {
                  width: `${fittedSize.width}px`,
                  height: `${fittedSize.height}px`,
                  transform: cropEditing
                    ? undefined
                    : `translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})`,
                  transformOrigin: "center center",
                }
              : undefined
          }
          onDoubleClick={handleDoubleClickImage}
          className={`relative shadow-[0_6px_24px_rgba(0,0,0,0.55)] ${
            loadedImage ? "block" : "hidden"
          } ${
            cropEditing
              ? "cursor-default"
              : isPanning
              ? "cursor-grabbing"
              : isZoomed
              ? "cursor-grab"
              : "cursor-ew-resize"
          }`}
        >
          <canvas
            ref={canvasRef}
            onPointerDown={(e) => {
              if (!loadedImage || cropEditing) return;
              if (isZoomed) {
                e.preventDefault();
                panStartRef.current = {
                  startX: e.clientX,
                  startY: e.clientY,
                  origX: panRef.current.x,
                  origY: panRef.current.y,
                };
                setIsPanning(true);
              } else {
                setIsDraggingSplit(true);
                updateSplitFromClientX(e.clientX);
              }
            }}
            className="block w-full h-full"
          />

          {/* Interactive Non-Destructive Crop & Straighten Overlay */}
          {loadedImage && fittedSize && cropEditing && (
            <div className="absolute inset-0 z-20 select-none">
              {/* 4 Dimmed Exterior Masks */}
              <div
                style={{
                  left: 0,
                  top: 0,
                  right: 0,
                  height: `${(crop.y * 100).toFixed(3)}%`,
                }}
                className="absolute bg-black/62 pointer-events-none"
              />
              <div
                style={{
                  left: 0,
                  right: 0,
                  top: `${((crop.y + crop.height) * 100).toFixed(3)}%`,
                  bottom: 0,
                }}
                className="absolute bg-black/62 pointer-events-none"
              />
              <div
                style={{
                  left: 0,
                  top: `${(crop.y * 100).toFixed(3)}%`,
                  width: `${(crop.x * 100).toFixed(3)}%`,
                  height: `${(crop.height * 100).toFixed(3)}%`,
                }}
                className="absolute bg-black/62 pointer-events-none"
              />
              <div
                style={{
                  left: `${((crop.x + crop.width) * 100).toFixed(3)}%`,
                  right: 0,
                  top: `${(crop.y * 100).toFixed(3)}%`,
                  height: `${(crop.height * 100).toFixed(3)}%`,
                }}
                className="absolute bg-black/62 pointer-events-none"
              />

              {/* Active Crop Box + Rule-of-Thirds Grid + 8 Resize Handles */}
              <div
                style={{
                  left: `${(crop.x * 100).toFixed(3)}%`,
                  top: `${(crop.y * 100).toFixed(3)}%`,
                  width: `${(crop.width * 100).toFixed(3)}%`,
                  height: `${(crop.height * 100).toFixed(3)}%`,
                }}
                onPointerDown={(e) => startCropDrag("move", e)}
                className="absolute border-[1.5px] border-white shadow-[0_0_0_1px_rgba(0,0,0,0.65)] cursor-move"
              >
                {/* Rule-of-Thirds Grid (highlighted while dragging handles or straightening) */}
                <div
                  className={`absolute inset-0 pointer-events-none transition-opacity duration-150 ${
                    showRuleOfThirdsGrid ? "opacity-90" : "opacity-30"
                  }`}
                >
                  <div className="absolute inset-y-0 left-1/3 w-px bg-white/75" />
                  <div className="absolute inset-y-0 left-2/3 w-px bg-white/75" />
                  <div className="absolute inset-x-0 top-1/3 h-px bg-white/75" />
                  <div className="absolute inset-x-0 top-2/3 h-px bg-white/75" />
                </div>

                {/* 4 Corner Handles */}
                <div
                  onPointerDown={(e) => startCropDrag("nw", e)}
                  className="absolute -top-1.5 -left-1.5 w-3.5 h-3.5 bg-white border border-[#141414] rounded-xs cursor-nwse-resize shadow"
                />
                <div
                  onPointerDown={(e) => startCropDrag("ne", e)}
                  className="absolute -top-1.5 -right-1.5 w-3.5 h-3.5 bg-white border border-[#141414] rounded-xs cursor-nesw-resize shadow"
                />
                <div
                  onPointerDown={(e) => startCropDrag("sw", e)}
                  className="absolute -bottom-1.5 -left-1.5 w-3.5 h-3.5 bg-white border border-[#141414] rounded-xs cursor-nesw-resize shadow"
                />
                <div
                  onPointerDown={(e) => startCropDrag("se", e)}
                  className="absolute -bottom-1.5 -right-1.5 w-3.5 h-3.5 bg-white border border-[#141414] rounded-xs cursor-nwse-resize shadow"
                />

                {/* 4 Edge Handles */}
                <div
                  onPointerDown={(e) => startCropDrag("n", e)}
                  className="absolute -top-1 left-1/2 -translate-x-1/2 w-6 h-2 bg-white border border-[#141414] rounded-xs cursor-ns-resize shadow"
                />
                <div
                  onPointerDown={(e) => startCropDrag("s", e)}
                  className="absolute -bottom-1 left-1/2 -translate-x-1/2 w-6 h-2 bg-white border border-[#141414] rounded-xs cursor-ns-resize shadow"
                />
                <div
                  onPointerDown={(e) => startCropDrag("w", e)}
                  className="absolute top-1/2 -left-1 -translate-y-1/2 w-2 h-6 bg-white border border-[#141414] rounded-xs cursor-ew-resize shadow"
                />
                <div
                  onPointerDown={(e) => startCropDrag("e", e)}
                  className="absolute top-1/2 -right-1 -translate-y-1/2 w-2 h-6 bg-white border border-[#141414] rounded-xs cursor-ew-resize shadow"
                />
              </div>
            </div>
          )}

          {/* Post-LUT Live Preview Overlay Layer (Frame -> Logo -> Crisp QR), clipped to 'After' side */}
          {loadedImage && fittedSize && overlayGeometry && !cropEditing && (
            <div
              style={{
                clipPath: effectiveHoldBefore
                  ? "inset(0 100% 0 0)"
                  : `inset(0 0 0 ${(splitPos * 100).toFixed(3)}%)`,
              }}
              className="absolute inset-0 pointer-events-none overflow-hidden"
            >
              {overlayGeometry.framePreview && (
                <img
                  src={overlayGeometry.framePreview.dataUrl}
                  alt="Frame Overlay"
                  className="absolute inset-0 w-full h-full object-fill"
                />
              )}

              {overlayGeometry.logoBox && (
                <img
                  src={overlayGeometry.logoBox.dataUrl}
                  alt="Logo Overlay"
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
                  alt="QR Stamp Overlay"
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

          {/* Dedicated Before/After Split Handle */}
          {loadedImage &&
            fittedSize &&
            !effectiveHoldBefore &&
            !cropEditing && (
              <div
                style={{
                  left: `${(splitPos * 100).toFixed(3)}%`,
                  transform: `translateX(-50%) scaleX(${1 / zoom})`,
                }}
                onPointerDown={(e) => {
                  e.stopPropagation();
                  e.preventDefault();
                  setIsDraggingSplit(true);
                }}
                onDoubleClick={(e) => {
                  e.stopPropagation();
                  setSplitPos(0.5);
                }}
                title="Drag Before/After split line (double-click handle for 50%)"
                className="absolute inset-y-0 w-5 flex items-center justify-center cursor-ew-resize z-10"
              >
                <div className="h-full w-px bg-white/80 shadow-[0_0_4px_rgba(0,0,0,0.9)] pointer-events-none" />
                <div
                  style={{ transform: `scaleY(${1 / zoom})` }}
                  className="absolute top-1/2 -translate-y-1/2 w-5 h-5 rounded-full bg-[#181818]/92 border border-white/85 flex items-center justify-center text-white shadow-md pointer-events-none"
                >
                  <MoveHorizontal className="w-3 h-3" />
                </div>
              </div>
            )}
        </div>

        {!loadedImage && (
          <div className="flex flex-col items-center justify-center text-center px-6 py-6 gap-3 max-w-[440px]">
            <div className="w-11 h-11 rounded-md bg-[#232323] border border-[#3a3a3a] flex items-center justify-center text-[#75b8ff] shadow-[0_6px_18px_rgba(0,0,0,0.45)]">
              <ImagePlus className="w-5 h-5" />
            </div>
            <div className="space-y-1">
              <p className="text-[14px] font-semibold text-[#ededed]">
                Open a Photo, Folder, or Camera RAW
              </p>
              <p className="text-[11.5px] text-[#a4a4a4] leading-relaxed">
                Drop CR2, CR3, NEF, ARW, DNG, JPEG, PNG, or TIFF onto the
                stage, paste with Ctrl+V, or connect a camera in Live Capture.
              </p>
            </div>
            <div className="flex items-center gap-2 mt-1">
              <button
                type="button"
                onClick={onBrowseImage}
                className="flex items-center gap-1.5 px-3.5 py-1.5 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white font-medium text-[11.5px] cursor-pointer shadow-[0_2px_8px_rgba(0,0,0,0.4)]"
              >
                <ImagePlus className="w-3.5 h-3.5" />
                <span>Open Photo</span>
              </button>
              {onOpenFolder && (
                <button
                  type="button"
                  onClick={onOpenFolder}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#2b2b2b] hover:bg-[#383838] border border-[#444444] text-[11.5px] text-[#ebebeb] cursor-pointer"
                >
                  <FolderOpen className="w-3.5 h-3.5 text-[#f5be7d]" />
                  <span>Open Folder</span>
                </button>
              )}
              <button
                type="button"
                onClick={onLoadSampleChart}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#222222] hover:bg-[#303030] border border-[#3a3a3a] text-[11.5px] text-[#cccccc] cursor-pointer"
              >
                <Sparkles className="w-3.5 h-3.5 text-[#e68619]" />
                <span>Test Chart</span>
              </button>
            </div>
          </div>
        )}

        {webglError && (
          <div className="absolute inset-0 bg-[#1a1a1a]/95 flex items-center justify-center p-4 text-center text-[#e34850] text-[11px]">
            {webglError}
          </div>
        )}

        {loadedImage && (
          <>
            {/* Top-left metadata + active Star/Reject badge pill */}
            <div className="absolute top-2.5 left-2.5 flex items-center gap-1.5 px-2.5 py-1 rounded bg-[#141414]/92 border border-[#363636] text-[11px] text-[#dcdcdc] pointer-events-none max-w-[56%] z-20">
              {loadedImage.sourceIsRaw && (
                <span className="px-1 rounded-xs bg-[#e68619] text-[#141414] font-bold tracking-tight">
                  RAW
                </span>
              )}
              {cropIsModified && (
                <span className="px-1 rounded-xs bg-[#2680eb]/30 border border-[#2680eb]/70 text-[#9ecbff] text-[9.5px] font-semibold">
                  Cropped
                </span>
              )}
              <span className="truncate font-medium">
                {loadedImage.sourceLabel}
              </span>
              <span className="text-[#a4a4a4] tabular-nums shrink-0">
                {effectiveCroppedOrigDims.width}×{effectiveCroppedOrigDims.height}
              </span>
              {activePhotoCull?.rejected ? (
                <span className="flex items-center gap-0.5 px-1.5 py-0.2 rounded bg-[#421c20] border border-[#7c3238] text-[#ff9ea3] text-[10px] font-semibold shrink-0">
                  <Ban className="w-2.5 h-2.5" />
                  <span>Rejected</span>
                </span>
              ) : (activePhotoCull?.rating ?? 0) > 0 ? (
                <span className="flex items-center gap-0.5 px-1.5 py-0.2 rounded bg-[#332712] border border-[#6e5220] text-[#ffd17a] text-[10px] font-semibold tabular-nums shrink-0">
                  <Star className="w-2.5 h-2.5 fill-[#ffd17a]" />
                  <span>{activePhotoCull?.rating}</span>
                </span>
              ) : null}
            </div>

            {/* Top-right Crop & Straighten, Rotate 90°, Compare (\), & Back to Live View */}
            <div className="absolute top-2.5 right-2.5 flex items-center gap-1.5 z-20">
              {onReturnToLiveView && (
                <button
                  type="button"
                  onClick={onReturnToLiveView}
                  className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#2680eb] hover:bg-[#3892ff] border border-[#3892ff] text-white text-[11px] font-semibold cursor-pointer shadow-sm"
                >
                  <Video className="w-3.5 h-3.5" />
                  <span>Back to Live View</span>
                </button>
              )}

              <button
                type="button"
                onClick={() => {
                  resetZoomToFit();
                  setCropEditing((v) => !v);
                }}
                title="Interactive Crop & Straighten"
                className={`flex items-center gap-1 px-2.5 py-1 rounded border text-[11px] font-medium cursor-pointer transition-colors ${
                  cropEditing
                    ? "bg-[#2680eb] border-[#3892ff] text-white"
                    : cropIsModified
                    ? "bg-[#1a293a]/95 border-[#2f5d8c] text-[#9ecbff] hover:border-[#4b85c2]"
                    : "bg-[#141414]/92 border-[#3a3a3a] text-[#d8d8d8] hover:border-[#5a5a5a]"
                }`}
              >
                <Crop className="w-3.5 h-3.5" />
                <span>{cropEditing ? "Done Crop" : "Crop"}</span>
              </button>

              <button
                type="button"
                onClick={handleRotate90Cw}
                title="Rotate 90° clockwise (R)"
                className="p-1.5 rounded bg-[#141414]/92 border border-[#3a3a3a] hover:border-[#5a5a5a] text-[#d8d8d8] hover:text-white cursor-pointer transition-colors"
              >
                <RotateCw className="w-3.5 h-3.5" />
              </button>

              <button
                type="button"
                onPointerDown={(e) => {
                  e.stopPropagation();
                  setHoldBefore(true);
                }}
                onPointerUp={() => setHoldBefore(false)}
                onPointerLeave={() => setHoldBefore(false)}
                title="Hold (or hold \ key) to view ungraded original"
                className={`flex items-center gap-1 px-2.5 py-1 rounded border text-[11px] cursor-pointer transition-colors ${
                  effectiveHoldBefore
                    ? "bg-[#2680eb] border-[#3892ff] text-white"
                    : "bg-[#141414]/92 border-[#3a3a3a] text-[#d8d8d8] hover:border-[#5a5a5a]"
                }`}
              >
                <Eye className="w-3.5 h-3.5" />
                <span>{effectiveHoldBefore ? "Original" : "Compare"}</span>
              </button>
            </div>

            {/* Floating Interactive Crop & Straighten Toolbar (when Crop Mode is active) */}
            {cropEditing ? (
              <div className="absolute bottom-2.5 inset-x-3 flex justify-center pointer-events-none z-30">
                <div className="pointer-events-auto max-w-[780px] w-full bg-[#1c1c1c]/96 border border-[#3f3f3f] rounded-md px-3 py-2 shadow-[0_12px_32px_rgba(0,0,0,0.68)] space-y-2">
                  <div className="flex flex-wrap items-center justify-between gap-1.5">
                    <div className="flex flex-wrap items-center gap-1">
                      {ASPECT_PRESETS.map((p) => {
                        const active = crop.aspectPreset === p.key;
                        return (
                          <button
                            key={p.key}
                            type="button"
                            onClick={() => handleSelectAspectPreset(p.key)}
                            className={`px-2 py-0.5 rounded text-[10.5px] font-medium border transition-colors cursor-pointer ${
                              active
                                ? "bg-[#2680eb] border-[#4b9cff] text-white"
                                : "bg-[#262626] hover:bg-[#323232] border-[#3a3a3a] text-[#d4d4d4]"
                            }`}
                          >
                            {p.label}
                          </button>
                        );
                      })}

                      <button
                        type="button"
                        disabled={
                          crop.aspectPreset === "free" ||
                          crop.aspectPreset === "1x1"
                        }
                        onClick={handleFlipCropOrientation}
                        title="Flip aspect orientation (Landscape ↔ Portrait)"
                        className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#262626] hover:bg-[#333333] disabled:opacity-40 border border-[#3c3c3c] text-[10.5px] text-[#dcdcdc] cursor-pointer"
                      >
                        <ArrowLeftRight className="w-3 h-3 text-[#75b8ff]" />
                        <span>
                          {crop.aspectLandscape ? "Landscape" : "Portrait"}
                        </span>
                      </button>
                    </div>

                    <div className="flex items-center gap-1.5">
                      {cropIsModified && (
                        <button
                          type="button"
                          onClick={() =>
                            onChangeCrop({
                              ...DEFAULT_CROP_STRAIGHTEN,
                              aspectLandscape:
                                loadedImage.origWidth >= loadedImage.origHeight,
                            })
                          }
                          className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#2a2a2a] hover:bg-[#363636] border border-[#3e3e3e] text-[10.5px] text-[#d6d6d6] cursor-pointer"
                        >
                          <RotateCcw className="w-3 h-3" />
                          <span>Reset</span>
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => setCropEditing(false)}
                        className="flex items-center gap-1 px-3 py-0.5 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white font-semibold text-[11px] cursor-pointer"
                      >
                        <Check className="w-3.5 h-3.5" />
                        <span>Apply</span>
                      </button>
                    </div>
                  </div>

                  {/* Straighten Horizon Slider (-15° to +15° with auto-scale corner guard) */}
                  <div className="grid grid-cols-[74px_1fr_48px] items-center gap-2">
                    <span className="text-[10.5px] font-medium text-[#d4d4d4]">
                      Straighten
                    </span>
                    <input
                      type="range"
                      min={-15}
                      max={15}
                      step={0.1}
                      value={crop.straightenDeg}
                      onPointerDown={() => setDraggingStraighten(true)}
                      onPointerUp={() => setDraggingStraighten(false)}
                      onPointerCancel={() => setDraggingStraighten(false)}
                      onChange={(e) =>
                        onChangeCrop({
                          ...crop,
                          straightenDeg: Number(e.target.value),
                        })
                      }
                      onDoubleClick={() =>
                        onChangeCrop({ ...crop, straightenDeg: 0 })
                      }
                      title="Straighten horizon (-15° to +15° with automatic corner scale; double-click for 0°)"
                      className="cb-slider"
                    />
                    <span className="text-[10.5px] text-right font-medium text-[#9ecbff] tabular-nums">
                      {crop.straightenDeg > 0
                        ? `+${crop.straightenDeg.toFixed(1)}°`
                        : `${crop.straightenDeg.toFixed(1)}°`}
                    </span>
                  </div>
                </div>
              </div>
            ) : (
              /* Standard Bottom HUD: Before/Split% | Optional Live Cam Direct Print | Floating Zoom HUD + Active Grade */
              <div className="absolute bottom-2 inset-x-2.5 flex items-center justify-between gap-2 pointer-events-none text-[10.5px] z-20">
                <div className="flex items-center gap-1">
                  <span className="px-1.5 py-0.5 rounded bg-[#121212]/88 text-[#c0c0c0] border border-[#2f2f2f]">
                    Before
                  </span>
                  <span className="px-1.5 py-0.5 rounded bg-[#121212]/88 text-[#cfcfcf] tabular-nums border border-[#2f2f2f] hidden sm:inline-block">
                    Split {Math.round(splitPos * 100)}%
                  </span>
                </div>

                {onReturnToLiveView &&
                  quickPrintJob &&
                  onChangeQuickPrintJob &&
                  onDirectPrintActiveLiveShot && (
                    <div className="pointer-events-auto">
                      <LivePrintCluster
                        size="sm"
                        printJob={quickPrintJob}
                        onChangePrintJob={onChangeQuickPrintJob}
                        busyPrinting={busyQuickPrinting}
                        onPreviewPrintFile={onPreviewPrintActiveLiveShot}
                        onOpenLastPrintPreview={onOpenLastPrintPreview}
                        onStatusToast={onStatusToast}
                        buttonLabel={
                          activeLiveShotIndex
                            ? `Print #${String(activeLiveShotIndex).padStart(
                                3,
                                "0"
                              )}`
                            : "Print Shot"
                        }
                        buttonTitle="Immediately print this captured Live Cam photo with active grade, crop, sharpness & overlays"
                        onPrint={onDirectPrintActiveLiveShot}
                      />
                    </div>
                  )}

                <div className="flex items-center gap-1.5 pointer-events-auto">
                  {/* Compact Floating Zoom HUD: - | Fit / 100% / 200% | + | Reset */}
                  <div className="flex items-center rounded bg-[#141414]/92 border border-[#383838] shadow-[0_4px_14px_rgba(0,0,0,0.5)] overflow-hidden">
                    <button
                      type="button"
                      disabled={zoom <= 1.005}
                      onClick={() => applyZoomAnchoredAt(zoom / 1.35)}
                      title="Zoom out (-)"
                      className="p-1 text-[#d2d2d2] hover:bg-[#272727] disabled:opacity-35 cursor-pointer"
                    >
                      <Minus className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        if (zoom > 1.01) {
                          resetZoomToFit();
                        } else {
                          const target1to1 =
                            zoom100Ratio > 1.08 ? zoom100Ratio : 2.0;
                          applyZoomAnchoredAt(target1to1);
                        }
                      }}
                      title="Click or double-click image to toggle Fit ↔ 100% (0 to reset)"
                      className="px-1.5 py-0.5 min-w-[40px] text-center font-medium text-[#ebebeb] hover:bg-[#272727] tabular-nums cursor-pointer"
                    >
                      {zoomDisplayLabel}
                    </button>
                    <button
                      type="button"
                      disabled={zoom >= maxZoom - 0.01}
                      onClick={() => applyZoomAnchoredAt(zoom * 1.35)}
                      title="Zoom in (+)"
                      className="p-1 text-[#d2d2d2] hover:bg-[#272727] disabled:opacity-35 cursor-pointer"
                    >
                      <Plus className="w-3 h-3" />
                    </button>
                    {zoom > 1.005 && (
                      <button
                        type="button"
                        onClick={resetZoomToFit}
                        title="Reset zoom & pan to Fit (0)"
                        className="flex items-center gap-0.5 px-1.5 py-0.5 border-l border-[#333333] text-[10px] text-[#9ecbff] hover:bg-[#272727] cursor-pointer"
                      >
                        <RotateCcw className="w-2.5 h-2.5" />
                        <span>Reset</span>
                      </button>
                    )}
                  </div>

                  <span className="px-1.5 py-0.5 rounded bg-[#121212]/88 text-[#75b8ff] border border-[#2f2f2f] font-medium pointer-events-none hidden sm:inline-block">
                    {previewLut?.gradeTitle ?? "After"}
                  </span>
                </div>
              </div>
            )}
          </>
        )}
      </div>

      {/* Image color-space or decode warnings */}
      {loadedImage && loadedImage.warnings.length > 0 && (
        <div className="px-3 py-1 bg-[#2b2216] border-t border-[#4d391d] flex items-start gap-1.5 text-[10.5px] text-[#f2be7e] shrink-0">
          <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5 text-[#e68619]" />
          <span className="leading-snug">{loadedImage.warnings[0]}</span>
        </div>
      )}

      {/* Collapsible Bottom Workstation Filmstrip with Star/Reject Culling Filter Bar */}
      {showBottomStrip && (
        <div className="bg-[#191919] border-t border-[#2f2f2f] shrink-0">
          <div className="px-3 py-1.5 flex items-center justify-between gap-2 text-[10.5px] text-[#b0b0b0]">
            <div className="flex items-center gap-2 min-w-0 flex-wrap">
              <button
                type="button"
                onClick={onToggleFilmstripCollapsed}
                className="flex items-center gap-1.5 font-medium text-[#e0e0e0] hover:text-white cursor-pointer"
              >
                {filmstripCollapsed ? (
                  <ChevronUp className="w-3.5 h-3.5 text-[#9a9a9a]" />
                ) : (
                  <ChevronDown className="w-3.5 h-3.5 text-[#9a9a9a]" />
                )}
                <span className="tabular-nums">
                  {effectiveStripMode === "live"
                    ? `Captured Snapshots (${
                        cullFilter === "all"
                          ? liveFilmstrip.length
                          : `${filteredLiveFilmstrip.length}/${liveFilmstrip.length}`
                      })`
                    : `${folderName ?? "Folder"} (${filteredFolderItems.length}/${folderItems.length})`}
                </span>
              </button>

              {hasLiveStrip && hasFolderStrip && (
                <div className="flex items-center gap-1 p-0.5 rounded bg-[#121212] border border-[#303030]">
                  <button
                    type="button"
                    onClick={() => setFilmstripSource("live")}
                    className={`px-2 py-0.5 rounded text-[10px] cursor-pointer ${
                      effectiveStripMode === "live"
                        ? "bg-[#2680eb] text-white font-medium"
                        : "text-[#a4a4a4] hover:text-white"
                    }`}
                  >
                    Live ({liveFilmstrip.length})
                  </button>
                  <button
                    type="button"
                    onClick={() => setFilmstripSource("folder")}
                    className={`px-2 py-0.5 rounded text-[10px] cursor-pointer ${
                      effectiveStripMode === "folder"
                        ? "bg-[#2680eb] text-white font-medium"
                        : "text-[#a4a4a4] hover:text-white"
                    }`}
                  >
                    Folder ({folderItems.length})
                  </button>
                </div>
              )}

              {/* Compact Culling Filter Bar: All | Rated 3+ | Hide Rejected */}
              <div className="flex items-center gap-0.5 p-0.5 rounded bg-[#121212] border border-[#303030]">
                {(
                  [
                    ["all", "All"],
                    ["rated_3_plus", "Rated 3+"],
                    ["hide_rejected", "Hide Rejected"],
                  ] as [CullFilterMode, string][]
                ).map(([mode, label]) => (
                  <button
                    key={mode}
                    type="button"
                    onClick={() => onChangeCullFilter(mode)}
                    className={`px-2 py-0.5 rounded text-[10px] transition-colors cursor-pointer ${
                      cullFilter === mode
                        ? "bg-[#2c2c2c] text-white font-medium border border-[#484848]"
                        : "text-[#9e9e9e] hover:text-[#e2e2e2]"
                    }`}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              {gdrivePendingCount > 0 && onRetryAllGDriveUploads && (
                <button
                  type="button"
                  onClick={onRetryAllGDriveUploads}
                  title="Retry all pending or failed Google Drive photo uploads"
                  className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#1f344d] hover:bg-[#284463] border border-[#3a628f] text-[#cce4ff] text-[10px] font-semibold cursor-pointer"
                >
                  <RefreshCw className="w-2.5 h-2.5" />
                  <span>Retry All Pending ({gdrivePendingCount})</span>
                </button>
              )}

              <span className="hidden xl:inline text-[#9c9c9c]">
                Keys: 1–5 Star · X Reject · ←/→ Navigate
              </span>

              {effectiveStripMode === "folder" && onClearFolder && (
                <button
                  type="button"
                  onClick={onClearFolder}
                  title="Close folder filmstrip"
                  className="p-0.5 rounded hover:bg-[#2d2d2d] text-[#9a9a9a] hover:text-white cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              )}

              {effectiveStripMode === "live" &&
                liveFilmstrip.length > 0 &&
                onClearLiveFilmstrip && (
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

              <button
                type="button"
                onClick={onToggleFilmstripCollapsed}
                className="px-1.5 py-0.5 rounded bg-[#232323] hover:bg-[#303030] border border-[#353535] text-[10px] text-[#d2d2d2] cursor-pointer"
              >
                {filmstripCollapsed ? "Show" : "Hide"}
              </button>
            </div>
          </div>

          {!filmstripCollapsed && effectiveStripMode === "live" && (
            <div className="px-3 pb-2 flex items-center gap-1.5 overflow-x-auto">
              {filteredLiveFilmstrip.length === 0 ? (
                <div className="py-2 text-[10.5px] text-[#969696]">
                  {liveFilmstrip.length === 0
                    ? "Waiting for camera shutter..."
                    : "No shots match the active culling filter."}
                </div>
              ) : (
                filteredLiveFilmstrip.map((shot) => {
                  const selected = activeLiveShotIndex === shot.shotIndex;
                  const cull = photoCullMap[shot.sourcePath];
                  const isRejected = Boolean(cull?.rejected);
                  const rating = cull?.rating ?? 0;
                  const uploadJob =
                    gdriveJobsBySource[shot.sourcePath] ??
                    (shot.savedPath
                      ? gdriveJobsBySource[shot.savedPath]
                      : undefined);
                  return (
                    <div
                      key={`${shot.shotIndex}-${shot.sourcePath}`}
                      className={`relative group shrink-0 w-[96px] h-[68px] rounded overflow-hidden border bg-[#111111] ${
                        selected
                          ? "border-[#2680eb] ring-1 ring-[#2680eb]"
                          : isRejected
                          ? "border-[#5a2629]"
                          : "border-[#363636] hover:border-[#555555]"
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => onSelectLiveShot(shot)}
                        title={`#${shot.shotIndex} ${shot.fileName}`}
                        className="w-full h-full block cursor-pointer"
                      >
                        <img
                          src={shot.thumbDataUrl}
                          alt={shot.fileName}
                          className={`w-full h-full object-cover block transition-opacity ${
                            isRejected ? "opacity-40 grayscale" : ""
                          }`}
                        />
                      </button>

                      <span className="absolute top-0.5 left-0.5 px-1 rounded-xs bg-black/78 text-[8.5px] text-[#dcdcdc] tabular-nums pointer-events-none">
                        #{String(shot.shotIndex).padStart(3, "0")}
                      </span>

                      {/* Google Drive Upload Status Badge */}
                      {uploadJob && (
                        uploadJob.status === "failed" ? (
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              onRetryGDriveUpload?.(uploadJob.id);
                            }}
                            title={`Failed: ${
                              uploadJob.errorReason ?? "Upload error"
                            } — click to retry`}
                            className="absolute top-0.5 left-9 px-1 py-0.2 rounded-xs bg-[#6b1e23]/95 hover:bg-[#8a262c] text-[#ffc4c8] text-[7.5px] font-semibold flex items-center gap-0.5 cursor-pointer"
                          >
                            <AlertTriangle className="w-2.5 h-2.5" />
                            <span>Retry</span>
                          </button>
                        ) : uploadJob.status === "uploading" ? (
                          <span
                            title="Uploading to Google Drive..."
                            className="absolute top-0.5 left-9 px-1 py-0.2 rounded-xs bg-[#18385c]/92 text-[#9fd0ff] text-[7.5px] font-semibold flex items-center gap-0.5 pointer-events-none"
                          >
                            <Loader2 className="w-2.5 h-2.5 animate-spin" />
                          </span>
                        ) : uploadJob.status === "queued_offline" ? (
                          <span
                            title={
                              uploadJob.errorReason ??
                              "Queued offline — will upload automatically"
                            }
                            className="absolute top-0.5 left-9 px-1 py-0.2 rounded-xs bg-[#4a3519]/92 text-[#ffd093] text-[7.5px] font-semibold flex items-center gap-0.5 pointer-events-none"
                          >
                            <CloudOff className="w-2.5 h-2.5" />
                          </span>
                        ) : (
                          <span
                            title="Uploaded to Google Drive"
                            className="absolute top-0.5 left-9 px-1 py-0.2 rounded-xs bg-[#164230]/92 text-[#89f0c2] text-[7.5px] font-semibold flex items-center gap-0.5 pointer-events-none"
                          >
                            <Cloud className="w-2.5 h-2.5" />
                          </span>
                        )
                      )}

                      {isRejected ? (
                        <span className="absolute bottom-0.5 left-0.5 px-1 py-0.2 rounded-xs bg-[#4e1d21]/92 text-[#ff9fa4] text-[8px] font-semibold flex items-center gap-0.5 pointer-events-none">
                          <Ban className="w-2.5 h-2.5" />
                          <span>REJ</span>
                        </span>
                      ) : rating > 0 ? (
                        <span className="absolute bottom-0.5 left-0.5 px-1 py-0.2 rounded-xs bg-black/82 text-[#ffd17a] text-[8.5px] font-semibold tabular-nums flex items-center gap-0.5 pointer-events-none">
                          <Star className="w-2.5 h-2.5 fill-[#ffd17a]" />
                          <span>{rating}</span>
                        </span>
                      ) : shot.isRaw ? (
                        <span className="absolute bottom-0.5 left-0.5 px-1 rounded-xs bg-[#e68619] text-[#141414] text-[8px] font-bold pointer-events-none">
                          RAW
                        </span>
                      ) : null}

                      {/* Hover Quick-Reject Button */}
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          onTogglePhotoRejected(shot.sourcePath);
                        }}
                        title={
                          isRejected
                            ? "Unreject photo (X)"
                            : "Reject photo (X)"
                        }
                        className={`absolute top-0.5 right-6 p-1 rounded transition-opacity cursor-pointer ${
                          isRejected
                            ? "bg-[#6e2429] text-white opacity-100"
                            : "bg-black/78 text-[#cccccc] hover:bg-[#5c2327] hover:text-white opacity-0 group-hover:opacity-100"
                        }`}
                      >
                        <X className="w-2.5 h-2.5" />
                      </button>

                      {shot.status === "saved" ? (
                        <span
                          title={
                            shot.printed ? "Saved & Printed" : "Saved to Output"
                          }
                          className="absolute bottom-0.5 right-0.5 px-1 py-0.2 rounded-xs bg-[#1e4735]/90 text-[#89f0c2] text-[8px] flex items-center gap-0.5 pointer-events-none"
                        >
                          <Check className="w-2.5 h-2.5" />
                          {shot.printed ? "PRT" : "OK"}
                        </span>
                      ) : shot.status === "pending" ? (
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            onSaveLiveShot(shot);
                          }}
                          title="Save this Preview-First shot now"
                          className="absolute bottom-0.5 right-0.5 px-1 py-0.5 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white text-[8.5px] font-semibold flex items-center gap-0.5 cursor-pointer"
                        >
                          <Save className="w-2.5 h-2.5" />
                          <span>Save</span>
                        </button>
                      ) : null}

                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          onQuickPrintLiveShot(shot);
                        }}
                        title={`Print #${shot.shotIndex} (${shot.fileName})`}
                        className="absolute top-0.5 right-0.5 p-1 rounded bg-black/80 hover:bg-[#2680eb] text-[#e6e6e6] hover:text-white opacity-85 group-hover:opacity-100 transition-colors cursor-pointer"
                      >
                        <Printer className="w-2.5 h-2.5" />
                      </button>
                    </div>
                  );
                })
              )}
            </div>
          )}

          {!filmstripCollapsed && effectiveStripMode === "folder" && (
            <div className="px-3 pb-2 flex items-center gap-1.5 overflow-x-auto">
              {filteredFolderItems.length === 0 ? (
                <div className="py-2 text-[10.5px] text-[#969696]">
                  No folder photos match the active culling filter.
                </div>
              ) : (
                filteredFolderItems.map((item) => {
                  const selected = activeSourcePath === item.path;
                  const thumb = folderThumbs[item.path];
                  const cull = photoCullMap[item.path];
                  const isRejected = Boolean(cull?.rejected);
                  const rating = cull?.rating ?? 0;
                  return (
                    <div
                      key={item.path}
                      className={`relative group shrink-0 w-[96px] h-[68px] rounded overflow-hidden border bg-[#111111] ${
                        selected
                          ? "border-[#2680eb] ring-1 ring-[#2680eb]"
                          : isRejected
                          ? "border-[#5a2629]"
                          : "border-[#363636] hover:border-[#585858]"
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => onSelectFolderItem?.(item.path)}
                        title={item.fileName}
                        className="w-full h-full block text-left cursor-pointer"
                      >
                        {thumb ? (
                          <img
                            src={thumb}
                            alt={item.fileName}
                            className={`w-full h-full object-cover block transition-opacity ${
                              isRejected ? "opacity-40 grayscale" : ""
                            }`}
                          />
                        ) : (
                          <div className="w-full h-full flex items-center justify-center px-1 text-[9.5px] text-[#8f8f8f] truncate">
                            {item.fileName}
                          </div>
                        )}
                      </button>

                      {item.isRaw && (
                        <span className="absolute top-0.5 left-0.5 px-1 rounded-xs bg-[#e68619] text-[#141414] text-[8px] font-bold pointer-events-none">
                          RAW
                        </span>
                      )}

                      {/* Hover Quick Star / Reject controls */}
                      <div className="absolute top-0.5 right-0.5 flex items-center gap-0.5">
                        {rating > 0 && (
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              onSetPhotoRating(
                                item.path,
                                rating >= 5 ? 0 : rating + 1
                              );
                            }}
                            title={`Rated ${rating}/5 (click to cycle or press 1–5)`}
                            className="px-1 py-0.5 rounded bg-black/82 text-[#ffd17a] text-[8px] font-semibold tabular-nums flex items-center gap-0.5 cursor-pointer"
                          >
                            <Star className="w-2.5 h-2.5 fill-[#ffd17a]" />
                            <span>{rating}</span>
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            onTogglePhotoRejected(item.path);
                          }}
                          title={
                            isRejected
                              ? "Unreject photo (X)"
                              : "Reject photo (X)"
                          }
                          className={`p-1 rounded transition-opacity cursor-pointer ${
                            isRejected
                              ? "bg-[#6e2429] text-white opacity-100"
                              : "bg-black/78 text-[#cccccc] hover:bg-[#5c2327] hover:text-white opacity-0 group-hover:opacity-100"
                          }`}
                        >
                          <X className="w-2.5 h-2.5" />
                        </button>
                      </div>

                      <span className="absolute inset-x-0 bottom-0 px-1 py-0.5 bg-black/75 text-[8.5px] text-[#e2e2e2] truncate pointer-events-none">
                        {isRejected ? `[X] ${item.fileName}` : item.fileName}
                      </span>
                    </div>
                  );
                })
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
};
