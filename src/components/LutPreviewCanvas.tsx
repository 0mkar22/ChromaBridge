import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  Eye,
  GripHorizontal,
  ImagePlus,
  Maximize2,
  Minimize2,
  MoveHorizontal,
  Printer,
  Save,
  Sparkles,
  Video,
} from "lucide-react";
import { WebGlLutRenderer } from "../lib/webglLutRenderer";
import type {
  Anchor9,
  FineTuneParams,
  LiveFilmstripItem,
  LoadedImagePayload,
  OverlayConfig,
  OverlayVisualAssets,
  PreviewLutPayload,
} from "../types/chroma";

interface LutPreviewCanvasProps {
  loadedImage: LoadedImagePayload | null;
  previewLut: PreviewLutPayload | null;
  fineTune: FineTuneParams;
  overlayConfig: OverlayConfig;
  overlayAssets: OverlayVisualAssets;
  liveFilmstrip: LiveFilmstripItem[];
  liveActive: boolean;
  activeLiveShotIndex: number | null;
  isDragHovering: boolean;
  isWideLayout: boolean;
  stackedHeight: number;
  isExpanded: boolean;
  onResizeStackedHeight: (nextHeight: number) => void;
  onToggleExpand: () => void;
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
  previewLut,
  fineTune,
  overlayConfig,
  overlayAssets,
  liveFilmstrip,
  liveActive,
  activeLiveShotIndex,
  isDragHovering,
  isWideLayout,
  stackedHeight,
  isExpanded,
  onResizeStackedHeight,
  onToggleExpand,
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
  const [isResizingStage, setIsResizingStage] = useState<boolean>(false);
  const [holdBefore, setHoldBefore] = useState<boolean>(false);
  const [webglError, setWebglError] = useState<string | null>(null);
  const [imageReadySeq, setImageReadySeq] = useState<number>(0);
  const [canvasBounds, setCanvasBounds] = useState<{
    left: number;
    top: number;
    width: number;
    height: number;
  } | null>(null);
  const [fittedSize, setFittedSize] = useState<{
    width: number;
    height: number;
  } | null>(null);

  const syncCanvasOverlayBounds = useCallback(() => {
    const stage = stageRef.current;
    if (!stage || !loadedImage) {
      setCanvasBounds(null);
      setFittedSize(null);
      return;
    }
    const sRect = stage.getBoundingClientRect();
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

    setFittedSize({ width: drawW, height: drawH });
    setCanvasBounds({
      left: Math.round((sRect.width - drawW) * 0.5),
      top: Math.round((sRect.height - drawH) * 0.5),
      width: drawW,
      height: drawH,
    });
  }, [loadedImage]);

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

  const updateSplitFromClientX = (clientX: number) => {
    const el = canvasRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    const norm = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    setSplitPos(norm);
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
      const next = Math.min(maxAllowed, Math.max(200, e.clientY - top));
      onResizeStackedHeight(next);
    };
    const onUp = () => setIsResizingStage(false);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [isResizingStage, onResizeStackedHeight]);

  // Compute exact pixel-identical Frame, Logo, and QR geometry matching `overlay_engine.rs`
  const overlayGeometry = useMemo(() => {
    if (!loadedImage || !canvasBounds) return null;
    const cw = canvasBounds.width;
    const ch = canvasBounds.height;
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
  }, [loadedImage, canvasBounds, overlayConfig, overlayAssets]);

  const fillAvailableSpace = isWideLayout || isExpanded;
  const showLiveStrip = liveActive || liveFilmstrip.length > 0;

  return (
    <section
      className={`bg-[#141414] flex flex-col min-w-0 ${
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
        className={`relative flex items-center justify-center w-full p-2 overflow-hidden select-none transition-colors ${
          fillAvailableSpace ? "flex-1 min-h-0" : ""
        } ${
          isDragHovering
            ? "bg-[#2680eb]/10 ring-2 ring-inset ring-[#2680eb]"
            : ""
        }`}
      >
        <canvas
          ref={canvasRef}
          style={
            fittedSize
              ? {
                  width: `${fittedSize.width}px`,
                  height: `${fittedSize.height}px`,
                }
              : undefined
          }
          onPointerDown={(e) => {
            if (!loadedImage) return;
            setIsDraggingSplit(true);
            updateSplitFromClientX(e.clientX);
          }}
          className={`cursor-ew-resize shadow-[0_6px_24px_rgba(0,0,0,0.55)] ${
            loadedImage ? "block" : "hidden"
          }`}
        />

        {/* Post-LUT Live Preview Overlay Layer (Frame -> Logo -> Crisp QR), clipped to 'After' side */}
        {loadedImage && canvasBounds && overlayGeometry && (
          <div
            style={{
              left: `${canvasBounds.left}px`,
              top: `${canvasBounds.top}px`,
              width: `${canvasBounds.width}px`,
              height: `${canvasBounds.height}px`,
              clipPath: holdBefore
                ? "inset(0 100% 0 0)"
                : `inset(0 0 0 ${(splitPos * 100).toFixed(2)}%)`,
            }}
            className="absolute pointer-events-none overflow-hidden"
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

        {/* Visible vertical Before/After split line & grab pill aligned to the actual image bounds */}
        {loadedImage && canvasBounds && !holdBefore && (
          <div
            style={{
              left: `${canvasBounds.left + canvasBounds.width * splitPos}px`,
              top: `${canvasBounds.top}px`,
              height: `${canvasBounds.height}px`,
            }}
            className="absolute w-px bg-white/75 pointer-events-none shadow-[0_0_4px_rgba(0,0,0,0.85)]"
          >
            <div className="absolute top-1/2 -translate-x-1/2 -translate-y-1/2 w-5 h-5 rounded-full bg-[#181818]/90 border border-white/80 flex items-center justify-center text-white shadow-md">
              <MoveHorizontal className="w-3 h-3" />
            </div>
          </div>
        )}

        {!loadedImage && (
          <div className="flex flex-col items-center justify-center text-center px-5 py-4 gap-2.5">
            <div className="w-10 h-10 rounded-md bg-[#232323] border border-[#383838] flex items-center justify-center text-[#a6a6a6]">
              <ImagePlus className="w-5 h-5" />
            </div>
            <div className="space-y-0.5">
              <p className="text-[13px] font-medium text-[#e6e6e6]">
                Grab Photoshop Canvas or Drop Photo / RAW
              </p>
              <p className="text-[11px] text-[#9e9e9e]">
                Supports PSD sync, Live Camera Tether, CR2/CR3/NEF/ARW/DNG, or Ctrl+V
              </p>
            </div>
            <div className="flex items-center gap-2 mt-1">
              <button
                type="button"
                onClick={onBrowseImage}
                className="px-3 py-1.5 rounded bg-[#2b2b2b] hover:bg-[#383838] border border-[#444444] text-[11.5px] text-[#ebebeb] cursor-pointer"
              >
                Browse File
              </button>
              <button
                type="button"
                onClick={onLoadSampleChart}
                className="flex items-center gap-1 px-3 py-1.5 rounded bg-[#222222] hover:bg-[#303030] border border-[#3a3a3a] text-[11.5px] text-[#c4c4c4] cursor-pointer"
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
            <div className="absolute top-2.5 left-2.5 flex items-center gap-1.5 px-2 py-0.5 rounded bg-[#141414]/88 border border-[#363636] text-[10.5px] text-[#d6d6d6] pointer-events-none max-w-[65%]">
              {loadedImage.sourceIsRaw && (
                <span className="px-1 rounded-xs bg-[#e68619] text-[#141414] font-bold tracking-tight">
                  RAW
                </span>
              )}
              {loadedImage.sourceIsPs && (
                <span className="px-1 rounded-xs bg-[#2680eb] text-white font-semibold">
                  PS
                </span>
              )}
              <span className="truncate font-medium">
                {loadedImage.sourceLabel}
              </span>
              <span className="text-[#949494] tabular-nums shrink-0">
                {loadedImage.origWidth}×{loadedImage.origHeight}
              </span>
            </div>

            {/* Top-right Compare, Back to Live View & Expand buttons */}
            <div className="absolute top-2.5 right-2.5 flex items-center gap-1">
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
                title="Hold to view full ungraded original (hides LUT & overlays)"
                className={`flex items-center gap-1 px-2 py-0.5 rounded border text-[10.5px] cursor-pointer transition-colors ${
                  holdBefore
                    ? "bg-[#2680eb] border-[#3892ff] text-white"
                    : "bg-[#141414]/88 border-[#3a3a3a] text-[#d2d2d2] hover:border-[#5a5a5a]"
                }`}
              >
                <Eye className="w-3 h-3" />
                <span>{holdBefore ? "Original" : "Compare"}</span>
              </button>

              {!isWideLayout && (
                <button
                  type="button"
                  onClick={onToggleExpand}
                  title={
                    isExpanded
                      ? "Restore grading controls below preview"
                      : "Expand preview image to full window height"
                  }
                  className="p-1 rounded bg-[#141414]/88 border border-[#3a3a3a] hover:border-[#5a5a5a] text-[#d2d2d2] cursor-pointer"
                >
                  {isExpanded ? (
                    <Minimize2 className="w-3.5 h-3.5" />
                  ) : (
                    <Maximize2 className="w-3.5 h-3.5" />
                  )}
                </button>
              )}
            </div>

            {/* Bottom Before / Split % / After indicator */}
            <div className="absolute bottom-2 inset-x-2.5 flex items-center justify-between pointer-events-none text-[10.5px]">
              <span className="px-1.5 py-0.5 rounded bg-[#121212]/85 text-[#b4b4b4] border border-[#2f2f2f]">
                Before
              </span>
              <span className="px-1.5 py-0.5 rounded bg-[#121212]/85 text-[#c8c8c8] tabular-nums border border-[#2f2f2f]">
                Split {Math.round(splitPos * 100)}%
              </span>
              <span className="px-1.5 py-0.5 rounded bg-[#121212]/85 text-[#75b8ff] border border-[#2f2f2f] font-medium">
                {previewLut?.gradeTitle ?? "After"}
              </span>
            </div>
          </>
        )}
      </div>

      {/* Structured warnings from Photoshop document color mode / bit depth */}
      {loadedImage && loadedImage.warnings.length > 0 && (
        <div className="px-2.5 py-1 bg-[#2b2216] border-t border-[#4d391d] flex items-start gap-1.5 text-[10.5px] text-[#f2be7e] shrink-0">
          <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5 text-[#e68619]" />
          <span className="leading-snug">{loadedImage.warnings[0]}</span>
        </div>
      )}

      {/* Live Capture Session Filmstrip with Quick-Save & Quick-Print per thumbnail */}
      {showLiveStrip && (
        <div className="px-2.5 py-1.5 bg-[#191919] border-t border-[#2f2f2f] shrink-0 space-y-1">
          <div className="flex items-center justify-between text-[10px] text-[#a8a8a8]">
            <span className="font-medium text-[#d4d4d4]">
              Live Capture Filmstrip ({liveFilmstrip.length})
            </span>
            <span>
              {liveFilmstrip.length === 0
                ? "Waiting for camera shutter..."
                : "Click shot to inspect · Quick-Print icon on right"}
            </span>
          </div>

          {liveFilmstrip.length > 0 && (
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

                    {/* Saved / Pending badge */}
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

                    {/* Quick-Print Icon Button on every thumbnail */}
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
        </div>
      )}

      {/* Draggable bottom resize bar in compact stacked mode */}
      {!isWideLayout && !isExpanded && (
        <div
          onPointerDown={(e) => {
            e.preventDefault();
            setIsResizingStage(true);
          }}
          title="Drag vertically to resize image preview"
          className="h-2.5 bg-[#1c1c1c] hover:bg-[#2a2a2a] border-t border-[#2c2c2c] flex items-center justify-center cursor-ns-resize shrink-0 text-[#757575] hover:text-[#bdbdbd] transition-colors"
        >
          <GripHorizontal className="w-3.5 h-3" />
        </div>
      )}
    </section>
  );
};
