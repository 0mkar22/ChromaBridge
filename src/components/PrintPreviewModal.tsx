import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  Eye,
  Printer,
  RefreshCw,
  Ruler,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  PaperSizePreset,
  PrintExecutionReport,
  PrintJobConfig,
  PrintPreviewPayload,
} from "../types/chroma";

interface PrintPreviewModalProps {
  preview: PrintPreviewPayload;
  cacheNonce: number;
  printJob: PrintJobConfig;
  appDisplayDataUrl: string | null;
  onPrintExistingFile: (
    filePath: string,
    job: PrintJobConfig
  ) => Promise<PrintExecutionReport | null>;
  onStatusToast?: (msg: string, isError?: boolean) => void;
  onClose: () => void;
}

const PAPER_LABELS: Record<PaperSizePreset, string> = {
  "4x6": "4×6 in (10×15 cm)",
  "5x7": "5×7 in",
  "6x8": "6×8 in",
  a4: "A4 (210×297 mm)",
  letter: "Letter (8.5×11 in)",
  printer_default: "Printer Default",
};

export const PrintPreviewModal: React.FC<PrintPreviewModalProps> = ({
  preview,
  cacheNonce,
  printJob,
  appDisplayDataUrl,
  onPrintExistingFile,
  onStatusToast,
  onClose,
}) => {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const [showBleedGuide, setShowBleedGuide] = useState<boolean>(true);
  const [compareAppDisplay, setCompareAppDisplay] = useState<boolean>(false);
  const [holdCompare, setHoldCompare] = useState<boolean>(false);
  const [useFallbackDataUrl, setUseFallbackDataUrl] = useState<boolean>(false);
  const [printing, setPrinting] = useState<boolean>(false);
  const [lastReport, setLastReport] = useState<PrintExecutionReport | null>(
    null
  );
  const [sheetPx, setSheetPx] = useState<{ w: number; h: number }>({
    w: 320,
    h: 480,
  });

  useEffect(() => {
    setUseFallbackDataUrl(false);
    setLastReport(null);
  }, [preview.filePath, cacheNonce]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  const sheetAspect = useMemo(() => {
    const pw = Math.max(0.5, preview.paperWidthInches);
    const ph = Math.max(0.5, preview.paperHeightInches);
    return pw / ph;
  }, [preview.paperWidthInches, preview.paperHeightInches]);

  const syncSheetBox = useCallback(() => {
    const el = stageRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const availW = Math.max(120, rect.width - 28);
    const availH = Math.max(140, rect.height - 28);

    let drawW = availW;
    let drawH = drawW / sheetAspect;
    if (drawH > availH) {
      drawH = availH;
      drawW = drawH * sheetAspect;
    }
    setSheetPx({
      w: Math.round(drawW),
      h: Math.round(drawH),
    });
  }, [sheetAspect]);

  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => syncSheetBox());
    ro.observe(el);
    syncSheetBox();
    return () => ro.disconnect();
  }, [syncSheetBox]);

  const printFileSrc = useMemo(() => {
    if (useFallbackDataUrl) {
      return preview.previewDataUrl;
    }
    try {
      const converted = convertFileSrc(preview.filePath);
      const sep = converted.includes("?") ? "&" : "?";
      return `${converted}${sep}t=${cacheNonce}`;
    } catch {
      return preview.previewDataUrl;
    }
  }, [
    useFallbackDataUrl,
    preview.filePath,
    preview.previewDataUrl,
    cacheNonce,
  ]);

  // Exact proportional 3mm Safe Area / Bleed Guide inset (`3mm = 0.11811 in`)
  const bleedInset = useMemo(() => {
    const threeMmIn = 3.0 / 25.4;
    const xPct = Math.min(
      12,
      Math.max(0.8, (threeMmIn / Math.max(1, preview.paperWidthInches)) * 100)
    );
    const yPct = Math.min(
      12,
      Math.max(0.8, (threeMmIn / Math.max(1, preview.paperHeightInches)) * 100)
    );
    return { xPct, yPct };
  }, [preview.paperWidthInches, preview.paperHeightInches]);

  const showingOriginalDisplay =
    Boolean(appDisplayDataUrl) && (compareAppDisplay || holdCompare);
  const activeSrc =
    showingOriginalDisplay && appDisplayDataUrl
      ? appDisplayDataUrl
      : printFileSrc;

  const isBorderless = preview.fitMode === "fill_borderless";
  const hasPrinter = Boolean(printJob.printerName.trim());

  const handleOpenDriverProperties = async () => {
    if (!hasPrinter) {
      onStatusToast?.("Select a target printer first.", true);
      return;
    }
    try {
      await chromaApi.openPrinterDriverProperties(printJob.printerName);
    } catch (err) {
      onStatusToast?.(String(err), true);
    }
  };

  const handlePrintNow = async () => {
    if (!hasPrinter) {
      onStatusToast?.("Select a target printer first.", true);
      return;
    }
    setPrinting(true);
    try {
      const rep = await onPrintExistingFile(preview.filePath, printJob);
      if (rep) {
        setLastReport(rep);
        if (!rep.warning) {
          onClose();
        }
      }
    } finally {
      setPrinting(false);
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/80 flex items-center justify-center p-3 select-none"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[760px] h-[min(88vh,760px)] flex flex-col bg-[#1e1e23] border border-[#3d3d46] rounded-xl shadow-[0_24px_60px_rgba(0,0,0,0.85)] overflow-hidden"
      >
        {/* Header Bar */}
        <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 bg-[#17171b] border-b border-[#303038] shrink-0">
          <div className="flex items-center gap-2 min-w-0">
            <Printer className="w-4 h-4 text-[#6cb2ff] shrink-0" />
            <h2 className="text-[13px] font-semibold text-[#f0f0f4] truncate">
              Print Sheet Preview
            </h2>
            {hasPrinter && (
              <span
                title={printJob.printerName}
                className="px-2 py-0.5 rounded-md bg-[#24242b] border border-[#3a3a44] text-[10.5px] text-[#cfcfd6] truncate max-w-[220px]"
              >
                {printJob.printerName}
              </span>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setShowBleedGuide((v) => !v)}
              title="Toggle 3mm Safe Area / Borderless Bleed Guide"
              className={`flex items-center gap-1 px-2 py-1 rounded border text-[10.5px] font-medium cursor-pointer transition-colors ${
                showBleedGuide
                  ? "bg-[#1a3047] border-[#2f5b87] text-[#9ed0ff]"
                  : "bg-[#242424] border-[#3b3b3b] text-[#c4c4c4] hover:bg-[#2d2d2d]"
              }`}
            >
              <Ruler className="w-3 h-3 shrink-0" />
              <span>3mm Bleed Guide</span>
            </button>

            {appDisplayDataUrl && (
              <button
                type="button"
                onClick={() => setCompareAppDisplay((v) => !v)}
                onPointerDown={() => setHoldCompare(true)}
                onPointerUp={() => setHoldCompare(false)}
                onPointerLeave={() => setHoldCompare(false)}
                title="Click or hold to compare Exact Print File vs. Original App Display"
                className={`flex items-center gap-1 px-2.5 py-1 rounded border text-[10.5px] font-medium cursor-pointer transition-colors ${
                  showingOriginalDisplay
                    ? "bg-[#2680eb] border-[#3892ff] text-white"
                    : "bg-[#242424] border-[#3b3b3b] text-[#dcdcdc] hover:bg-[#2e2e2e]"
                }`}
              >
                <Eye className="w-3 h-3 shrink-0" />
                <span>
                  {showingOriginalDisplay
                    ? "Viewing: App Display"
                    : "Viewing: Exact Print File"}
                </span>
              </button>
            )}

            <button
              type="button"
              onClick={onClose}
              title="Close Print Preview (Esc)"
              className="p-1 rounded hover:bg-[#303030] text-[#b4b4b4] hover:text-white cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Driver Borderless Rejection Warning Banner (if printer reported rejection) */}
        {lastReport?.warning && (
          <div className="px-3.5 py-2 bg-[#332214] border-b border-[#6b4623] flex items-start gap-2 text-[11px] text-[#ffd8a8] shrink-0">
            <AlertTriangle className="w-4 h-4 text-[#ff9f43] shrink-0 mt-0.5" />
            <div className="flex-1 leading-snug">{lastReport.warning}</div>
          </div>
        )}

        {/* Realistic White Paper Sheet Stage */}
        <div
          ref={stageRef}
          className="flex-1 min-h-0 bg-[#111111] relative flex items-center justify-center p-3.5 overflow-hidden"
        >
          {/* Physical Paper Sheet Mockup */}
          <div
            style={{
              width: `${sheetPx.w}px`,
              height: `${sheetPx.h}px`,
            }}
            className="relative bg-white shadow-[0_14px_40px_rgba(0,0,0,0.78)] ring-1 ring-white/15 overflow-hidden transition-[width,height] duration-150"
          >
            <div
              className={`w-full h-full flex items-center justify-center ${
                isBorderless ? "p-0" : "p-[2.4%]"
              }`}
            >
              <img
                src={activeSrc}
                alt="Exact Print Sheet Preview"
                onError={() => {
                  if (!useFallbackDataUrl) {
                    setUseFallbackDataUrl(true);
                  }
                }}
                className={`w-full h-full block ${
                  isBorderless ? "object-cover" : "object-contain"
                }`}
              />
            </div>

            {/* 3mm Safe Area / Bleed Dashed Guide */}
            {showBleedGuide && (
              <div
                style={{
                  left: `${bleedInset.xPct.toFixed(2)}%`,
                  right: `${bleedInset.xPct.toFixed(2)}%`,
                  top: `${bleedInset.yPct.toFixed(2)}%`,
                  bottom: `${bleedInset.yPct.toFixed(2)}%`,
                }}
                className="absolute border border-dashed border-[#3898ff]/90 shadow-[0_0_0_1px_rgba(0,0,0,0.38)] pointer-events-none"
              >
                <span className="absolute top-1 left-1 px-1.5 py-0.5 rounded bg-black/75 text-[9px] font-medium text-[#b8dcff] tracking-tight">
                  3mm Safe / Bleed Guide
                </span>
              </div>
            )}

            {/* Mode Badge in Bottom-Left of Sheet */}
            <div className="absolute bottom-1.5 right-1.5 px-2 py-0.5 rounded bg-black/78 border border-white/15 text-[9.5px] font-medium text-[#efefef] pointer-events-none">
              {showingOriginalDisplay
                ? "Original App Display"
                : isBorderless
                ? "Exact Print File · Full-Bleed Borderless"
                : "Exact Print File · Fit on Sheet"}
            </div>
          </div>
        </div>

        {/* Metadata Readout Strip */}
        <div className="px-3.5 py-2 bg-[#181818] border-t border-[#2f2f2f] flex flex-wrap items-center justify-between gap-2 text-[10.5px] text-[#d4d4d4] shrink-0">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-semibold text-[#f0f0f0] tabular-nums">
              {preview.width}×{preview.height} px
            </span>
            <span className="text-[#666666]">·</span>
            <span
              className={`inline-flex items-center gap-1 px-1.5 py-0.5 rounded font-semibold tabular-nums ${
                preview.effectiveDpi >= 280
                  ? "bg-[#163326] border border-[#285e46] text-[#8ef0c0]"
                  : preview.effectiveDpi >= 180
                  ? "bg-[#262626] border border-[#424242] text-[#e0e0e0]"
                  : "bg-[#382714] border border-[#6e4b23] text-[#ffd194]"
              }`}
            >
              <CheckCircle2 className="w-3 h-3 shrink-0" />
              <span>{preview.effectiveDpi} DPI</span>
            </span>
            <span className="text-[#666666]">·</span>
            <span>
              {PAPER_LABELS[preview.paperSize]} (
              {preview.orientation === "landscape" ? "Landscape" : "Portrait"})
            </span>
          </div>

          <div className="flex items-center gap-2 text-[#bcbcbc]">
            <span className="px-1.5 py-0.5 rounded bg-[#222222] border border-[#383838] text-[#d8d8d8]">
              {isBorderless ? "Fill / Borderless" : "Fit (Preserve Frame)"}
            </span>
            <span className="px-1.5 py-0.5 rounded bg-[#222222] border border-[#383838] text-[#9ed0ff]">
              24-bit {preview.iccProfile}
            </span>
          </div>
        </div>

        {/* Footer Actions */}
        <div className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 bg-[#161616] border-t border-[#323232] shrink-0">
          <button
            type="button"
            disabled={!hasPrinter}
            onClick={() => void handleOpenDriverProperties()}
            title="Open native Windows Printing Preferences to check Photo Paper Type & Borderless settings"
            className="flex items-center gap-1.5 px-3 py-1.5 rounded bg-[#1d2a3a] hover:bg-[#25364a] disabled:opacity-45 border border-[#325173] text-[#badbff] text-[11.5px] font-medium cursor-pointer transition-colors"
          >
            <SlidersHorizontal className="w-3.5 h-3.5 shrink-0" />
            <span>Printer Driver Properties</span>
            <ExternalLink className="w-3 h-3 opacity-80 shrink-0" />
          </button>

          <div className="flex items-center gap-2 ml-auto">
            <button
              type="button"
              onClick={onClose}
              className="px-3.5 py-1.5 rounded bg-[#2b2b2b] hover:bg-[#383838] border border-[#424242] text-[#e0e0e0] text-[11.5px] font-medium cursor-pointer"
            >
              Close
            </button>

            <button
              type="button"
              disabled={printing || !hasPrinter}
              onClick={() => void handlePrintNow()}
              title="Send this exact previewed 24-bit sRGB file directly to the printer without re-rendering"
              className="flex items-center gap-1.5 px-4 py-1.5 rounded bg-[#2680eb] hover:bg-[#3892ff] active:bg-[#1d6fd1] disabled:opacity-45 text-white font-semibold text-[12px] cursor-pointer shadow-md transition-colors"
            >
              {printing ? (
                <RefreshCw className="w-3.5 h-3.5 animate-spin shrink-0" />
              ) : (
                <Printer className="w-3.5 h-3.5 shrink-0" />
              )}
              <span>
                {printing
                  ? "Sending to Printer..."
                  : `Print Now${printJob.copies > 1 ? ` (×${printJob.copies})` : ""}`}
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
