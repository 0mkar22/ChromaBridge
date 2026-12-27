import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  Aperture,
  ExternalLink,
  Eye,
  History,
  Minus,
  Plus,
  Printer,
  RefreshCw,
  Settings2,
  SlidersHorizontal,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  PaperSizePreset,
  PrinterInfo,
  PrintFitMode,
  PrintJobConfig,
  PrintMediaType,
} from "../types/chroma";

interface LivePrintClusterProps {
  printJob: PrintJobConfig;
  onChangePrintJob: (next: PrintJobConfig) => void;
  size?: "lg" | "sm";
  busyPrinting: boolean;
  disabled?: boolean;
  buttonLabel?: string;
  buttonTitle: string;
  onPrint: (resolvedJob: PrintJobConfig) => void;
  onCaptureAndPrintNew?: (resolvedJob: PrintJobConfig) => void;
  onPreviewPrintFile?: (resolvedJob: PrintJobConfig) => void;
  onOpenLastPrintPreview?: (resolvedJob: PrintJobConfig) => void;
  onStatusToast?: (msg: string, isError?: boolean) => void;
}

const PAPER_SHORT_LABELS: Record<PaperSizePreset, string> = {
  "4x6": "4×6",
  "5x7": "5×7",
  "6x8": "6×8",
  a4: "A4",
  letter: "Letter",
  printer_default: "Auto",
};

export const LivePrintCluster: React.FC<LivePrintClusterProps> = ({
  printJob,
  onChangePrintJob,
  size = "lg",
  busyPrinting,
  disabled = false,
  buttonLabel = "Print",
  buttonTitle,
  onPrint,
  onCaptureAndPrintNew,
  onPreviewPrintFile,
  onOpenLastPrintPreview,
  onStatusToast,
}) => {
  const clusterRef = useRef<HTMLDivElement | null>(null);
  const [popoverOpen, setPopoverOpen] = useState<boolean>(false);
  const [printers, setPrinters] = useState<PrinterInfo[]>([]);
  const [loadingPrinters, setLoadingPrinters] = useState<boolean>(false);

  const printJobRef = useRef<PrintJobConfig>(printJob);
  printJobRef.current = printJob;

  const refreshPrinters = useCallback(async () => {
    setLoadingPrinters(true);
    try {
      const list = await chromaApi.listPrinters();
      setPrinters(list);
      if (list.length > 0) {
        const cur = printJobRef.current;
        const matched =
          list.find((p) => p.name === cur.printerName) ??
          list.find((p) => p.isDefault) ??
          list[0];
        if (matched && matched.name !== cur.printerName) {
          onChangePrintJob({
            ...cur,
            printerName: matched.name,
          });
        }
      }
    } catch {
      // Non-fatal
    } finally {
      setLoadingPrinters(false);
    }
  }, [onChangePrintJob]);

  useEffect(() => {
    void refreshPrinters();
  }, [refreshPrinters]);

  useEffect(() => {
    if (!popoverOpen) return;
    const onPointerDown = (e: PointerEvent) => {
      if (
        clusterRef.current &&
        !clusterRef.current.contains(e.target as Node)
      ) {
        setPopoverOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setPopoverOpen(false);
    };
    window.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [popoverOpen]);

  const activePrinterObj = printers.find((p) => p.name === printJob.printerName);
  const hasPrinter = Boolean(printJob.printerName.trim());
  const isOffline = Boolean(activePrinterObj?.isOffline);

  const maxPrinterChars = size === "lg" ? 16 : 14;
  const shortPrinterLabel = hasPrinter
    ? printJob.printerName.length > maxPrinterChars
      ? `${printJob.printerName.slice(0, maxPrinterChars - 1)}…`
      : printJob.printerName
    : "Select Printer";

  const handlePrimaryPrint = () => {
    if (!hasPrinter) {
      setPopoverOpen(true);
      void refreshPrinters();
      return;
    }
    onPrint(printJob);
  };

  const handleOpenDriverProperties = async () => {
    if (!hasPrinter) return;
    try {
      await chromaApi.openPrinterDriverProperties(printJob.printerName);
    } catch (err) {
      onStatusToast?.(String(err), true);
    }
  };

  const isLarge = size === "lg";

  return (
    <div ref={clusterRef} className="relative flex items-center">
      <div
        className={`flex items-stretch rounded-full bg-[#181818]/96 border border-[#454545] shadow-[0_8px_24px_rgba(0,0,0,0.62)] overflow-hidden ${
          isLarge ? "min-h-[48px] sm:min-h-[50px]" : ""
        }`}
      >
        <button
          type="button"
          disabled={disabled || busyPrinting}
          onClick={handlePrimaryPrint}
          title={buttonTitle}
          className={`flex items-center bg-[#2680eb] hover:bg-[#3892ff] active:bg-[#1e6fd1] disabled:opacity-50 text-white font-semibold cursor-pointer transition-colors ${
            isLarge
              ? "gap-2 pl-5 pr-4 py-3 text-[15px] leading-none"
              : "gap-1.5 pl-3 pr-2.5 py-1.5 text-[11.5px]"
          }`}
        >
          {busyPrinting ? (
            <RefreshCw
              className={`${
                isLarge ? "w-[19px] h-[19px]" : "w-3.5 h-3.5"
              } animate-spin shrink-0`}
            />
          ) : (
            <Printer
              className={`${
                isLarge ? "w-[19px] h-[19px]" : "w-3.5 h-3.5"
              } shrink-0`}
            />
          )}
          <span className="whitespace-nowrap tabular-nums">
            {busyPrinting ? "Printing..." : buttonLabel}
          </span>
        </button>

        <button
          type="button"
          onClick={() => {
            setPopoverOpen((o) => {
              const next = !o;
              if (next && printers.length === 0) {
                void refreshPrinters();
              }
              return next;
            });
          }}
          title={`Target printer: ${
            hasPrinter ? printJob.printerName : "None"
          } (${PAPER_SHORT_LABELS[printJob.paperSize]} · ${
            printJob.copies
          }x) — click for paper, borderless & in-app print preview`}
          className={`flex items-center border-l border-[#3c3c3c] cursor-pointer transition-colors ${
            isLarge
              ? "gap-2 px-4 py-3 text-[13px] leading-none"
              : "gap-1 px-2.5 py-1 text-[10.5px]"
          } ${
            popoverOpen
              ? "bg-[#2e2e2e] text-white"
              : "bg-[#1b1b1b] hover:bg-[#272727] text-[#e2e2e2]"
          }`}
        >
          <span
            className={`${
              isLarge ? "w-2 h-2" : "w-1.5 h-1.5"
            } rounded-full shrink-0 ${
              !hasPrinter || isOffline ? "bg-[#e68619]" : "bg-[#2d9d78]"
            }`}
          />
          <span
            className={`${
              isLarge ? "max-w-[132px]" : "max-w-[96px]"
            } truncate font-medium`}
          >
            {shortPrinterLabel}
          </span>
          <span className="text-[#b0b0b0] tabular-nums hidden sm:inline">
            · {PAPER_SHORT_LABELS[printJob.paperSize]}
            {printJob.copies > 1 ? ` ×${printJob.copies}` : ""}
          </span>
          <Settings2
            className={`${
              isLarge ? "w-4 h-4" : "w-3 h-3"
            } text-[#c0c0c0] shrink-0 ml-0.5`}
          />
        </button>
      </div>

      {popoverOpen && (
        <div
          onPointerDown={(e) => e.stopPropagation()}
          className="absolute bottom-full right-0 mb-2.5 w-[312px] max-w-[92vw] max-h-[82vh] overflow-y-auto rounded-md bg-[#222222] border border-[#444444] shadow-[0_14px_36px_rgba(0,0,0,0.8)] p-2.5 space-y-2 text-[11px] text-[#ebebeb] z-40"
        >
          <div className="flex items-center justify-between border-b border-[#333333] pb-1.5">
            <span className="font-semibold text-[11.5px] text-[#f0f0f0]">
              Quick Print Settings
            </span>
            <button
              type="button"
              onClick={() => void refreshPrinters()}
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

          <div className="space-y-1.5">
            <span className="text-[10px] text-[#bcbcbc] block">Printer</span>
            {printers.length > 0 ? (
              <select
                value={printJob.printerName}
                onChange={(e) =>
                  onChangePrintJob({
                    ...printJob,
                    printerName: e.target.value,
                  })
                }
                className="w-full px-2 py-1 rounded bg-[#161616] border border-[#3a3a3a] text-[#ebebeb] text-[11px]"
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
              <div className="px-2 py-1 rounded bg-[#171717] border border-[#343434] text-[10px] text-[#b0b0b0]">
                {loadingPrinters
                  ? "Scanning printers..."
                  : "No printers detected on OS."}
              </div>
            )}

            <button
              type="button"
              disabled={!hasPrinter}
              onClick={() => void handleOpenDriverProperties()}
              title="Open native OS Printing Preferences to inspect Photo Paper Type & Borderless options"
              className="w-full flex items-center justify-center gap-1.5 py-1.5 px-2 rounded bg-[#1c2836] hover:bg-[#243547] disabled:opacity-45 border border-[#2f4c6e] text-[#b8dbff] font-medium text-[10.5px] cursor-pointer transition-colors"
            >
              <SlidersHorizontal className="w-3 h-3 shrink-0" />
              <span>Printer Driver Properties</span>
              <ExternalLink className="w-2.5 h-2.5 opacity-80 shrink-0" />
            </button>
          </div>

          <div className="grid grid-cols-2 gap-1.5">
            <div className="space-y-0.5">
              <span className="text-[10px] text-[#bcbcbc] block">
                Paper Size
              </span>
              <select
                value={printJob.paperSize}
                onChange={(e) =>
                  onChangePrintJob({
                    ...printJob,
                    paperSize: e.target.value as PaperSizePreset,
                  })
                }
                className="w-full px-1.5 py-1 rounded bg-[#161616] border border-[#3a3a3a] text-[#ebebeb] text-[10.5px]"
              >
                <option value="4x6">4×6 in</option>
                <option value="5x7">5×7 in</option>
                <option value="6x8">6×8 in</option>
                <option value="a4">A4</option>
                <option value="letter">Letter</option>
                <option value="printer_default">Printer Default</option>
              </select>
            </div>

            <div className="space-y-0.5">
              <span className="text-[10px] text-[#bcbcbc] block">Fit Mode</span>
              <select
                value={printJob.fitMode}
                onChange={(e) =>
                  onChangePrintJob({
                    ...printJob,
                    fitMode: e.target.value as PrintFitMode,
                  })
                }
                className="w-full px-1.5 py-1 rounded bg-[#161616] border border-[#3a3a3a] text-[#ebebeb] text-[10.5px]"
              >
                <option value="fill_borderless">Fill / Borderless</option>
                <option value="fit">Fit Full Image</option>
              </select>
            </div>
          </div>

          <div className="space-y-0.5">
            <span className="text-[10px] text-[#bcbcbc] block">
              Paper / Media Type
            </span>
            <select
              value={printJob.mediaType ?? "auto_photo"}
              onChange={(e) =>
                onChangePrintJob({
                  ...printJob,
                  mediaType: e.target.value as PrintMediaType,
                })
              }
              className="w-full px-2 py-1 rounded bg-[#161616] border border-[#3a3a3a] text-[#ebebeb] text-[10.5px]"
            >
              <option value="auto_photo">
                Auto Photo Paper (Glossy LUT)
              </option>
              <option value="photo_glossy">Photo Paper Glossy</option>
              <option value="photo_high_gloss">Ultra / High Gloss Photo</option>
              <option value="photo_semi_gloss">Photo Paper Semi-Gloss</option>
              <option value="photo_matte">Photo Paper Matte</option>
              <option value="driver_default">Use Saved Driver Media</option>
              <option value="plain">Plain Paper</option>
            </select>
          </div>

          <div className="flex items-center justify-between pt-0.5">
            <span className="text-[10.5px] text-[#cfcfcf]">Copies</span>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() =>
                  onChangePrintJob({
                    ...printJob,
                    copies: Math.max(1, printJob.copies - 1),
                  })
                }
                className="p-1 rounded bg-[#2e2e2e] hover:bg-[#3a3a3a] border border-[#444444] text-[#ebebeb] cursor-pointer"
              >
                <Minus className="w-2.5 h-2.5" />
              </button>
              <span className="w-6 text-center font-semibold tabular-nums">
                {printJob.copies}
              </span>
              <button
                type="button"
                onClick={() =>
                  onChangePrintJob({
                    ...printJob,
                    copies: Math.min(10, printJob.copies + 1),
                  })
                }
                className="p-1 rounded bg-[#2e2e2e] hover:bg-[#3a3a3a] border border-[#444444] text-[#ebebeb] cursor-pointer"
              >
                <Plus className="w-2.5 h-2.5" />
              </button>
            </div>
          </div>

          {/* In-App Print Sheet Preview Actions */}
          <div className="flex items-center gap-1.5 pt-1.5 border-t border-[#323232]">
            {onPreviewPrintFile && (
              <button
                type="button"
                disabled={busyPrinting}
                onClick={() => {
                  setPopoverOpen(false);
                  onPreviewPrintFile(printJob);
                }}
                title="Open in-app Print Sheet Preview with 3mm Bleed Guide and App-Display comparison"
                className="flex-1 flex items-center justify-center gap-1 py-1.5 px-2 rounded bg-[#263445] hover:bg-[#304258] border border-[#3d5a7d] text-[#d6eaff] text-[10.5px] font-semibold cursor-pointer"
              >
                <Eye className="w-3 h-3 text-[#8bc2ff] shrink-0" />
                <span>Preview Print File</span>
              </button>
            )}
            {onOpenLastPrintPreview && (
              <button
                type="button"
                onClick={() => {
                  setPopoverOpen(false);
                  onOpenLastPrintPreview(printJob);
                }}
                title="Inspect the most recently generated print file inside ChromaBridge"
                className="flex items-center justify-center gap-1 py-1.5 px-2 rounded bg-[#282828] hover:bg-[#343434] border border-[#424242] text-[#dcdcdc] text-[10px] font-medium cursor-pointer"
              >
                <History className="w-3 h-3 text-[#b5b5b5] shrink-0" />
                <span>Last File</span>
              </button>
            )}
          </div>

          {onCaptureAndPrintNew && hasPrinter && (
            <button
              type="button"
              disabled={busyPrinting || disabled}
              onClick={() => {
                setPopoverOpen(false);
                onCaptureAndPrintNew(printJob);
              }}
              className="w-full flex items-center justify-center gap-1.5 py-1.5 px-2.5 rounded bg-[#2c2c2c] hover:bg-[#383838] border border-[#484848] text-[#f0f0f0] font-medium text-[10.5px] cursor-pointer"
            >
              <Aperture className="w-3 h-3 text-[#ff8b90]" />
              <span>Capture Live Frame & Print Now</span>
            </button>
          )}
        </div>
      )}
    </div>
  );
};
