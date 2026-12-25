import React, { useEffect, useState } from "react";
import { Minus, Plus, Printer, RefreshCw, X } from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  PaperSizePreset,
  PrinterInfo,
  PrintFitMode,
  PrintJobConfig,
  PrintOrientation,
} from "../types/chroma";

interface PrintModalProps {
  defaultPrinterName: string;
  defaultPaperSize: string;
  hasActiveOverlays: boolean;
  alreadyRenderedPath: string | null;
  targetLabel: string;
  onPrint: (job: PrintJobConfig, includeOverlays: boolean) => Promise<void>;
  onClose: () => void;
}

export const PrintModal: React.FC<PrintModalProps> = ({
  defaultPrinterName,
  defaultPaperSize,
  hasActiveOverlays,
  alreadyRenderedPath,
  targetLabel,
  onPrint,
  onClose,
}) => {
  const [printers, setPrinters] = useState<PrinterInfo[]>([]);
  const [loadingPrinters, setLoadingPrinters] = useState<boolean>(true);
  const [printerError, setPrinterError] = useState<string | null>(null);

  const [printerName, setPrinterName] = useState<string>(defaultPrinterName);
  const [paperSize, setPaperSize] = useState<PaperSizePreset>(
    (["4x6", "5x7", "6x8", "a4", "letter", "printer_default"].includes(
      defaultPaperSize
    )
      ? defaultPaperSize
      : "4x6") as PaperSizePreset
  );
  const [fitMode, setFitMode] = useState<PrintFitMode>("fill_borderless");
  const [orientation, setOrientation] = useState<PrintOrientation>("auto");
  const [copies, setCopies] = useState<number>(1);
  const [includeOverlays, setIncludeOverlays] =
    useState<boolean>(hasActiveOverlays);
  const [submitting, setSubmitting] = useState<boolean>(false);

  const refreshPrinters = async () => {
    setLoadingPrinters(true);
    setPrinterError(null);
    try {
      const list = await chromaApi.listPrinters();
      setPrinters(list);
      if (list.length > 0) {
        const preferred =
          list.find((p) => p.name === defaultPrinterName) ??
          list.find((p) => p.isDefault) ??
          list[0];
        setPrinterName(preferred.name);
      }
    } catch (err) {
      setPrinterError(String(err));
    } finally {
      setLoadingPrinters(false);
    }
  };

  useEffect(() => {
    refreshPrinters();
  }, []);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!printerName.trim()) return;
    setSubmitting(true);
    try {
      await onPrint(
        {
          printerName,
          paperSize,
          fitMode,
          orientation,
          copies,
        },
        includeOverlays
      );
      onClose();
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-3">
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-[356px] bg-[#242424] border border-[#3e3e3e] rounded-md shadow-2xl overflow-hidden"
      >
        <div className="flex items-center justify-between px-3 py-2 bg-[#1d1d1d] border-b border-[#333333]">
          <div className="flex items-center gap-1.5 min-w-0">
            <Printer className="w-3.5 h-3.5 text-[#6cb2ff] shrink-0" />
            <h2 className="text-[12px] font-semibold text-[#ebebeb] truncate">
              Direct Print — {targetLabel}
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1 rounded hover:bg-[#333333] text-[#a8a8a8] cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>

        <div className="p-3 space-y-2.5 text-[11px]">
          {/* OS Printer Dropdown */}
          <div className="space-y-1">
            <div className="flex items-center justify-between">
              <span className="text-[#dcdcdc] font-medium">Printer</span>
              <button
                type="button"
                onClick={refreshPrinters}
                className="flex items-center gap-1 text-[10px] text-[#8bc2ff] hover:underline cursor-pointer"
              >
                <RefreshCw
                  className={`w-2.5 h-2.5 ${
                    loadingPrinters ? "animate-spin" : ""
                  }`}
                />
                <span>Refresh</span>
              </button>
            </div>

            {printers.length > 0 ? (
              <select
                value={printerName}
                onChange={(e) => setPrinterName(e.target.value)}
                className="w-full px-2 py-1.5 rounded bg-[#171717] border border-[#3a3a3a] text-[#ebebeb]"
              >
                {printers.map((p) => (
                  <option key={p.name} value={p.name}>
                    {p.name}
                    {p.isDefault ? " (Default)" : ""}
                    {p.isOffline ? " [Offline]" : ""}
                  </option>
                ))}
              </select>
            ) : (
              <div className="px-2 py-1.5 rounded bg-[#181818] border border-[#343434] text-[10.5px] text-[#a6a6a6]">
                {loadingPrinters
                  ? "Detecting installed printers..."
                  : printerError ?? "No installed printers detected."}
              </div>
            )}
          </div>

          {/* Paper Size Preset */}
          <div className="grid grid-cols-[92px_1fr] items-center gap-2">
            <span className="text-[#cfcfcf]">Paper Size</span>
            <select
              value={paperSize}
              onChange={(e) => setPaperSize(e.target.value as PaperSizePreset)}
              className="px-2 py-1.5 rounded bg-[#171717] border border-[#3a3a3a] text-[#ebebeb]"
            >
              <option value="4x6">4×6 in (10×15 cm)</option>
              <option value="5x7">5×7 in</option>
              <option value="6x8">6×8 in</option>
              <option value="a4">A4</option>
              <option value="letter">Letter</option>
              <option value="printer_default">Printer Default</option>
            </select>
          </div>

          {/* Fit Mode */}
          <div className="grid grid-cols-[92px_1fr] items-center gap-2">
            <span className="text-[#cfcfcf]">Fit Mode</span>
            <select
              value={fitMode}
              onChange={(e) => setFitMode(e.target.value as PrintFitMode)}
              className="px-2 py-1.5 rounded bg-[#171717] border border-[#3a3a3a] text-[#ebebeb]"
            >
              <option value="fill_borderless">
                Fill / Borderless (Crop to fill)
              </option>
              <option value="fit">Fit (Preserve full image)</option>
            </select>
          </div>

          {/* Orientation */}
          <div className="grid grid-cols-[92px_1fr] items-center gap-2">
            <span className="text-[#cfcfcf]">Orientation</span>
            <select
              value={orientation}
              onChange={(e) =>
                setOrientation(e.target.value as PrintOrientation)
              }
              className="px-2 py-1.5 rounded bg-[#171717] border border-[#3a3a3a] text-[#ebebeb]"
            >
              <option value="auto">Auto (Match photo aspect)</option>
              <option value="portrait">Portrait</option>
              <option value="landscape">Landscape</option>
            </select>
          </div>

          {/* Copies Stepper (1 - 10) */}
          <div className="grid grid-cols-[92px_1fr] items-center gap-2">
            <span className="text-[#cfcfcf]">Copies</span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setCopies((c) => Math.max(1, c - 1))}
                className="p-1 rounded bg-[#2d2d2d] hover:bg-[#3a3a3a] border border-[#424242] text-[#e2e2e2] cursor-pointer"
              >
                <Minus className="w-3 h-3" />
              </button>
              <span className="w-8 text-center font-semibold tabular-nums text-[#ebebeb]">
                {copies}
              </span>
              <button
                type="button"
                onClick={() => setCopies((c) => Math.min(10, c + 1))}
                className="p-1 rounded bg-[#2d2d2d] hover:bg-[#3a3a3a] border border-[#424242] text-[#e2e2e2] cursor-pointer"
              >
                <Plus className="w-3 h-3" />
              </button>
            </div>
          </div>

          {/* Overlay Inclusion */}
          {alreadyRenderedPath ? (
            <div className="px-2 py-1.5 rounded bg-[#19241e] border border-[#2a4738] text-[10px] text-[#9de3c2]">
              Printing saved output file (already graded & composited).
            </div>
          ) : (
            hasActiveOverlays && (
              <label className="flex items-center gap-2 pt-0.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={includeOverlays}
                  onChange={(e) => setIncludeOverlays(e.target.checked)}
                  className="accent-[#2680eb]"
                />
                <span className="text-[#d6d6d6]">
                  Composite active Frame / Logo / QR Code on print
                </span>
              </label>
            )
          )}
        </div>

        <div className="flex items-center justify-end gap-1.5 px-3 py-2 bg-[#1d1d1d] border-t border-[#333333]">
          <button
            type="button"
            onClick={onClose}
            className="px-2.5 py-1 rounded bg-[#2d2d2d] hover:bg-[#383838] text-[#d6d6d6] text-[11px] cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={submitting || !printerName.trim()}
            className="flex items-center gap-1.5 px-3 py-1 rounded bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-45 text-white font-semibold text-[11px] cursor-pointer"
          >
            <Printer className="w-3.5 h-3.5" />
            <span>{submitting ? "Sending..." : "Print Now"}</span>
          </button>
        </div>
      </form>
    </div>
  );
};
