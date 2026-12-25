import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  Aperture,
  Minus,
  Plus,
  Printer,
  RefreshCw,
  Settings2,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  PaperSizePreset,
  PrinterInfo,
  PrintFitMode,
  PrintJobConfig,
} from "../types/chroma";

interface LivePrintClusterProps {
  printJob: PrintJobConfig;
  onChangePrintJob: (next: PrintJobConfig) => void;
  busyPrinting: boolean;
  disabled?: boolean;
  buttonLabel?: string;
  buttonTitle: string;
  onPrint: (resolvedJob: PrintJobConfig) => void;
  onCaptureAndPrintNew?: (resolvedJob: PrintJobConfig) => void;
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
  busyPrinting,
  disabled = false,
  buttonLabel = "Print",
  buttonTitle,
  onPrint,
  onCaptureAndPrintNew,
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
          onChangePrintJob({ ...cur, printerName: matched.name });
        }
      }
    } catch {
      // Non-fatal; error reported if user clicks Print without an installed printer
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

  const shortPrinterLabel = hasPrinter
    ? printJob.printerName.length > 14
      ? `${printJob.printerName.slice(0, 13)}…`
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

  return (
    <div ref={clusterRef} className="relative flex items-center">
      <div className="flex items-stretch rounded-full bg-[#181818]/95 border border-[#3e3e3e] shadow-[0_6px_18px_rgba(0,0,0,0.55)] overflow-hidden">
        <button
          type="button"
          disabled={disabled || busyPrinting}
          onClick={handlePrimaryPrint}
          title={buttonTitle}
          className="flex items-center gap-1.5 pl-3 pr-2.5 py-1.5 bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-50 text-white font-semibold text-[11.5px] cursor-pointer transition-colors"
        >
          {busyPrinting ? (
            <RefreshCw className="w-3.5 h-3.5 animate-spin shrink-0" />
          ) : (
            <Printer className="w-3.5 h-3.5 shrink-0" />
          )}
          <span className="whitespace-nowrap">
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
          }x) — click to configure`}
          className={`flex items-center gap-1 px-2.5 py-1 text-[10.5px] border-l border-[#3a3a3a] cursor-pointer transition-colors ${
            popoverOpen
              ? "bg-[#2e2e2e] text-white"
              : "bg-[#1b1b1b] hover:bg-[#272727] text-[#dcdcdc]"
          }`}
        >
          <span
            className={`w-1.5 h-1.5 rounded-full shrink-0 ${
              !hasPrinter || isOffline ? "bg-[#e68619]" : "bg-[#2d9d78]"
            }`}
          />
          <span className="max-w-[96px] truncate font-medium">
            {shortPrinterLabel}
          </span>
          <span className="text-[#a2a2a2] tabular-nums hidden sm:inline">
            · {PAPER_SHORT_LABELS[printJob.paperSize]}
            {printJob.copies > 1 ? ` ×${printJob.copies}` : ""}
          </span>
          <Settings2 className="w-3 h-3 text-[#b8b8b8] shrink-0 ml-0.5" />
        </button>
      </div>

      {popoverOpen && (
        <div
          onPointerDown={(e) => e.stopPropagation()}
          className="absolute bottom-full right-0 mb-2 w-[268px] rounded-md bg-[#222222] border border-[#424242] shadow-[0_12px_32px_rgba(0,0,0,0.75)] p-2.5 space-y-2 text-[11px] text-[#ebebeb] z-40"
        >
          <div className="flex items-center justify-between border-b border-[#333333] pb-1.5">
            <span className="font-semibold text-[11px] text-[#f0f0f0]">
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

          <div className="space-y-1">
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
                <option value="printer_default">Default</option>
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
