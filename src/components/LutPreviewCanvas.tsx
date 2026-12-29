import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronUp,
  Eye,
  FolderOpen,
  ImagePlus,
  Minus,
  MoveHorizontal,
  Plus,
  Printer,
  RotateCcw,
  Save,
  Sparkles,
  Video,
  X,
} from "lucide-react";
import { WebGlLutRenderer } from "../lib/webglLutRenderer";
import { LivePrintCluster } from "./LivePrintCluster";
import type {
  Anchor9,
  BatchFileItem,
  FineTuneParams,
  LiveFilmstripItem,
  LoadedImagePayload,
  OverlayConfig,
  OverlayVisualAssets,
  PreviewLutPayload,
  PrintJobConfig,
} from "../types/chroma";

interface LutPreviewCanvasProps {
  loadedImage: LoadedImagePayload | null;
  activeSourcePath?: string | null;
  previewLut: PreviewLutPayload | null;
  fineTune: FineTuneParams;
  overlayConfig: OverlayConfig;
  overlayAssets: OverlayVisualAssets;
  liveFilmstrip: LiveFilmstripItem[];
  liveActive: boolean;
  activeLiveShotIndex: number | null;
  folderName?: string | null;
  folderItems?: BatchFileItem[];
  folderThumbs?: Record<string, string>;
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
  overlayConfig,
  overlayAssets,
  liveFilmstrip,
  liveActive,
  activeLiveShotIndex,
  folderName = null,
  folderItems = [],
  folderThumbs = {},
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

  // Main Frame Zoom & Pan state (`zoom === 1.0` => Fit)
  const [zoom, setZoom] = useState<number>(1.0);
  const [pan, setPan] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
  const [isPanning, setIsPanning] = useState<boolean>(false);
  const [spacePressed, setSpacePressed] = useState<boolean>(false);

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

  // Ratio mapping `Fit` (`zoom = 1.0`) to `100%` (1:1 native proxy texel inspection) and up to `400%`
  const zoom100Ratio = useMemo(() => {
    if (!loadedImage || !fittedSize || fittedSize.width <= 0) return 2.0;
    const rawRatio = loadedImage.proxyWidth / fittedSize.width;
    return rawRatio > 1.08 ? rawRatio : 1.0;
  }, [loadedImage, fittedSize]);

  const maxZoom = useMemo(() => Math.max(4.0, zoom100Ratio * 4.0), [zoom100Ratio]);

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

      const availW = Math.max(40, stg.width - 16);
      const availH = Math.max(40, stg.height - 16);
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

  // Reset zoom to Fit automatically whenever a new photo is loaded
  const photoIdentityKey = loadedImage
    ? `${loadedImage.sourcePath ?? ""}::${loadedImage.sourceLabel}::${loadedImage.origWidth}x${loadedImage.origHeight}`
    : "";
  useEffect(() => {
    resetZoomToFit();
  }, [photoIdentityKey, resetZoomToFit]);

  // Spacebar-hold pan modifier (ignored while typing inside form inputs)
  useEffect(() => {
    const isEditable = (el: EventTarget | null): boolean => {
      if (!(el instanceof HTMLElement)) return false;
      const tag = el.tagName;
      return (
        tag === "INPUT" ||
        tag === "TEXTAREA" ||
        tag === "SELECT" ||
        el.isContentEditable
      );
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.code === "Space" && !isEditable(e.target)) {
        e.preventDefault();
        setSpacePressed(true);
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.code === "Space") {
        setSpacePressed(false);
      }
    };
    const onBlur = () => setSpacePressed(false);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, []);

  const syncCanvasOverlayBounds = useCallback(() => {
    const stage = stageRef.current;
    if (!stage || !loadedImage) {
      setFittedSize(null);
      return;
    }
    const sRect = stage.getBoundingClientRect();
    const stg = { width: sRect.width, height: sRect.height };
    setStageDims(stg);

    const availW = Math.max(40, sRect.width - 16);
    const availH = Math.max(40, sRect.height - 16);
    const imgAspect =
      loadedImage.proxyWidth / Math.max(1, loadedImage.proxyHeight);

    let drawW = availW;
    let drawH = drawW / imgAspect;
    if (drawH > availH) {
      drawH = availH;
      drawW = drawH * imgAspect;
    }
    drawW = Math.round(drawW);
    drawH = Math.round(drawH);

    const nextFit = { width: drawW, height: drawH };
    setFittedSize(nextFit);
    setPan((prev) => clampPan(prev.x, prev.y, zoomRef.current, nextFit, stg));
  }, [loadedImage, clampPan]);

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

  // Cursor-centered mouse wheel & trackpad pinch zoom
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage || !loadedImage) return;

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
  }, [loadedImage, applyZoomAnchoredAt]);

  useEffect(() => {
    if (!loadedImage || !rendererRef.current || !canvasRef.current) return;
    let cancelled = false;
    const img = new Image();
    img.onload = () => {
      if (cancelled || !rendererRef.current || !canvasRef.current) return;
      canvasRef.current.width = img.naturalWidth;
      canvasRef.current.height = img.naturalHeight;
      rendererRef.current.setImage(img);
      setImageReadySeq((s) => s + 1);
      requestAnimationFrame(() => syncCanvasOverlayBounds());
    };
    img.src = loadedImage.proxyDataUrl;
    return () => {
      cancelled = true;
    };
  }, [loadedImage, syncCanvasOverlayBounds]);

  useEffect(() => {
    if (!rendererRef.current) return;
    if (previewLut) {
      rendererRef.current.setLut(previewLut.size, previewLut.data);
    } else {
      rendererRef.current.uploadIdentityLut(17);
    }
    rendererRef.current.render(splitPos, holdBefore, fineTune);
  }, [previewLut, imageReadySeq]);

  useEffect(() => {
    if (!rendererRef.current || !loadedImage) return;
    rendererRef.current.render(splitPos, holdBefore, fineTune);
  }, [splitPos, holdBefore, fineTune, loadedImage, imageReadySeq]);

  // `getBoundingClientRect()` on the transformed canvas maps screen X accurately even when zoomed & panned!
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

  // Clamped drag-to-pan when zoomed in (or Space + drag)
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

  const handleDoubleClickImage = (e: React.MouseEvent) => {
    if (!loadedImage || !stageRef.current) return;
    if (zoom > 1.01) {
      resetZoomToFit();
      return;
    }
    const rect = stageRef.current.getBoundingClientRect();
    const cx = e.clientX - (rect.left + rect.width * 0.5);
    const cy = e.clientY - (rect.top + rect.height * 0.5);
    // Toggle to 100% (1:1 native pixel inspection; fallback 2.0x if image is smaller than viewport)
    const target1to1 = zoom100Ratio > 1.08 ? zoom100Ratio : 2.0;
    applyZoomAnchoredAt(target1to1, cx, cy);
  };

  const zoomDisplayLabel = useMemo(() => {
    if (zoom <= 1.005) return "Fit";
    const pct = Math.round((zoom / zoom100Ratio) * 100);
    return `${pct}%`;
  }, [zoom, zoom100Ratio]);

  // Compute exact pixel-identical Frame, Logo, and QR geometry inside local `fittedSize` space
  const overlayGeometry = useMemo(() => {
    if (!loadedImage || !fittedSize) return null;
    const cw = fittedSize.width;
    const ch = fittedSize.height;
    const shorter = Math.min(cw, ch);
    const isLandscape = loadedImage.origWidth >= loadedImage.origHeight;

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
  }, [loadedImage, fittedSize, overlayConfig, overlayAssets]);

  const hasLiveStrip = liveActive || liveFilmstrip.length > 0;
  const hasFolderStrip = folderItems.length > 0;
  const showBottomStrip = hasLiveStrip || hasFolderStrip;
  const effectiveStripMode: "live" | "folder" =
    hasLiveStrip && hasFolderStrip
      ? filmstripSource
      : hasLiveStrip
      ? "live"
      : "folder";
  const isZoomedOrPanMode = zoom > 1.005 || spacePressed;

  useEffect(() => {
    if (liveActive || liveFilmstrip.length > 0) {
      setFilmstripSource("live");
    } else if (folderItems.length > 0) {
      setFilmstripSource("folder");
    }
  }, [liveActive, liveFilmstrip.length, folderItems.length]);

  return (
    <section className="bg-[#141414] flex flex-col min-w-0 flex-1 min-h-0 h-full">
      <div
        ref={stageRef}
        className={`relative flex items-center justify-center w-full p-3 overflow-hidden select-none transition-colors flex-1 min-h-0 ${
          isDragHovering
            ? "bg-[#2680eb]/10 ring-2 ring-inset ring-[#2680eb]"
            : ""
        }`}
      >
        {/* Unified Zoom & Pan Stage Wrapper: keeps WebGL2 Canvas, Post-LUT Frame/Logo/QR, and Split Handle 100% pixel-locked */}
        <div
          style={
            fittedSize
              ? {
                  width: `${fittedSize.width}px`,
                  height: `${fittedSize.height}px`,
                  transform: `translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})`,
                  transformOrigin: "center center",
                }
              : undefined
          }
          onDoubleClick={handleDoubleClickImage}
          className={`relative shadow-[0_6px_24px_rgba(0,0,0,0.55)] ${
            loadedImage ? "block" : "hidden"
          } ${
            isPanning
              ? "cursor-grabbing"
              : isZoomedOrPanMode
              ? "cursor-grab"
              : "cursor-ew-resize"
          }`}
        >
          <canvas
            ref={canvasRef}
            onPointerDown={(e) => {
              if (!loadedImage) return;
              if (isZoomedOrPanMode) {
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

          {/* Post-LUT Live Preview Overlay Layer (Frame -> Logo -> Crisp QR), clipped to 'After' side */}
          {loadedImage && fittedSize && overlayGeometry && (
            <div
              style={{
                clipPath: holdBefore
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

          {/* Dedicated Before/After Split Handle (stops propagation so dragging handle never triggers canvas pan!) */}
          {loadedImage && fittedSize && !holdBefore && (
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
            {/* Top-left metadata pill */}
            <div className="absolute top-2.5 left-2.5 flex items-center gap-1.5 px-2.5 py-1 rounded bg-[#141414]/92 border border-[#363636] text-[11px] text-[#dcdcdc] pointer-events-none max-w-[58%] z-20">
              {loadedImage.sourceIsRaw && (
                <span className="px-1 rounded-xs bg-[#e68619] text-[#141414] font-bold tracking-tight">
                  RAW
                </span>
              )}
              <span className="truncate font-medium">
                {loadedImage.sourceLabel}
              </span>
              <span className="text-[#a4a4a4] tabular-nums shrink-0">
                {loadedImage.origWidth}×{loadedImage.origHeight}
              </span>
            </div>

            {/* Top-right Compare, Back to Live View & Expand buttons */}
            <div className="absolute top-2.5 right-2.5 flex items-center gap-1 z-20">
              {onReturnToLiveView && (
                <button
                  type="button"
                  onClick={onReturnToLiveView}
                  className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#2680eb] hover:bg-[#3892ff] border border-[#3892ff] text-white text-[10.5px] font-semibold cursor-pointer shadow-sm"
                >
                  <Video className="w-3 h-3" />
                  <span>Back to Live View</span>
                </button>
              )}

              <button
                type="button"
                onPointerDown={(e) => {
                  e.stopPropagation();
                  setHoldBefore(true);
                }}
                onPointerUp={() => setHoldBefore(false)}
                onPointerLeave={() => setHoldBefore(false)}
                title="Hold to view full ungraded original (hides LUT, sharpening & overlays)"
                className={`flex items-center gap-1 px-2.5 py-1 rounded border text-[11px] cursor-pointer transition-colors ${
                  holdBefore
                    ? "bg-[#2680eb] border-[#3892ff] text-white"
                    : "bg-[#141414]/92 border-[#3a3a3a] text-[#d8d8d8] hover:border-[#5a5a5a]"
                }`}
              >
                <Eye className="w-3.5 h-3.5" />
                <span>{holdBefore ? "Original" : "Compare"}</span>
              </button>
            </div>

            {/* Bottom HUD: Before/Split% | Optional Live Cam Direct Print | Floating Zoom HUD + Active Grade */}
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
                      buttonTitle="Immediately print this captured Live Cam photo with active grade, sharpness & overlays"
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
                    title="Zoom out (wheel down)"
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
                    title="Click or double-click image to toggle Fit ↔ 100% (1:1 pixel sharpness check)"
                    className="px-1.5 py-0.5 min-w-[40px] text-center font-medium text-[#ebebeb] hover:bg-[#272727] tabular-nums cursor-pointer"
                  >
                    {zoomDisplayLabel}
                  </button>
                  <button
                    type="button"
                    disabled={zoom >= maxZoom - 0.01}
                    onClick={() => applyZoomAnchoredAt(zoom * 1.35)}
                    title="Zoom in up to 400% (wheel up)"
                    className="p-1 text-[#d2d2d2] hover:bg-[#272727] disabled:opacity-35 cursor-pointer"
                  >
                    <Plus className="w-3 h-3" />
                  </button>
                  {zoom > 1.005 && (
                    <button
                      type="button"
                      onClick={resetZoomToFit}
                      title="Reset zoom & pan to Fit"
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

      {/* Collapsible Bottom Workstation Filmstrip (Live Capture Shots & Opened Folder Photos) */}
      {showBottomStrip && (
        <div className="bg-[#191919] border-t border-[#2f2f2f] shrink-0">
          <div className="px-3 py-1.5 flex items-center justify-between gap-2 text-[10.5px] text-[#b0b0b0]">
            <div className="flex items-center gap-2 min-w-0">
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
                    ? `Live Capture Filmstrip (${liveFilmstrip.length})`
                    : `${folderName ?? "Folder"} (${folderItems.length})`}
                </span>
              </button>

              {hasLiveStrip && hasFolderStrip && (
                <div className="flex items-center gap-1 ml-1 p-0.5 rounded bg-[#121212] border border-[#303030]">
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
            </div>

            <div className="flex items-center gap-2 shrink-0">
              <span className="hidden sm:inline text-[#9c9c9c]">
                {effectiveStripMode === "live"
                  ? liveFilmstrip.length === 0
                    ? "Waiting for camera shutter..."
                    : "Click thumbnail to inspect · Printer icon to print"
                  : "Click any photo or RAW to load onto Center Stage"}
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

              <button
                type="button"
                onClick={onToggleFilmstripCollapsed}
                className="px-1.5 py-0.5 rounded bg-[#232323] hover:bg-[#303030] border border-[#353535] text-[10px] text-[#d2d2d2] cursor-pointer"
              >
                {filmstripCollapsed ? "Show" : "Hide"}
              </button>
            </div>
          </div>

          {!filmstripCollapsed &&
            effectiveStripMode === "live" &&
            liveFilmstrip.length > 0 && (
              <div className="px-3 pb-2 flex items-center gap-1.5 overflow-x-auto">
                {liveFilmstrip.map((shot) => {
                  const selected = activeLiveShotIndex === shot.shotIndex;
                  return (
                    <div
                      key={`${shot.shotIndex}-${shot.sourcePath}`}
                      className={`relative group shrink-0 w-[92px] h-[64px] rounded overflow-hidden border bg-[#111111] ${
                        selected
                          ? "border-[#2680eb] ring-1 ring-[#2680eb]"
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
                          className="w-full h-full object-cover block"
                        />
                      </button>

                      <span className="absolute top-0.5 left-0.5 px-1 rounded-xs bg-black/75 text-[8.5px] text-[#dcdcdc] tabular-nums pointer-events-none">
                        #{String(shot.shotIndex).padStart(3, "0")}
                      </span>

                      {shot.isRaw && (
                        <span className="absolute bottom-0.5 left-0.5 px-1 rounded-xs bg-[#e68619] text-[#141414] text-[8px] font-bold pointer-events-none">
                          RAW
                        </span>
                      )}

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
                })}
              </div>
            )}

          {!filmstripCollapsed &&
            effectiveStripMode === "folder" &&
            folderItems.length > 0 && (
              <div className="px-3 pb-2 flex items-center gap-1.5 overflow-x-auto">
                {folderItems.map((item) => {
                  const selected = activeSourcePath === item.path;
                  const thumb = folderThumbs[item.path];
                  return (
                    <button
                      key={item.path}
                      type="button"
                      onClick={() => onSelectFolderItem?.(item.path)}
                      title={item.fileName}
                      className={`relative shrink-0 w-[92px] h-[64px] rounded overflow-hidden border bg-[#111111] text-left cursor-pointer ${
                        selected
                          ? "border-[#2680eb] ring-1 ring-[#2680eb]"
                          : "border-[#363636] hover:border-[#585858]"
                      }`}
                    >
                      {thumb ? (
                        <img
                          src={thumb}
                          alt={item.fileName}
                          className="w-full h-full object-cover block"
                        />
                      ) : (
                        <div className="w-full h-full flex items-center justify-center px-1 text-[9.5px] text-[#8f8f8f] truncate">
                          {item.fileName}
                        </div>
                      )}
                      {item.isRaw && (
                        <span className="absolute top-0.5 left-0.5 px-1 rounded-xs bg-[#e68619] text-[#141414] text-[8px] font-bold pointer-events-none">
                          RAW
                        </span>
                      )}
                      <span className="absolute inset-x-0 bottom-0 px-1 py-0.5 bg-black/72 text-[8.5px] text-[#e2e2e2] truncate pointer-events-none">
                        {item.fileName}
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
        </div>
      )}
    </section>
  );
};
