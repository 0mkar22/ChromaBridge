import React, { useCallback, useEffect, useState } from "react";
import {
  ExternalLink,
  Eye,
  History,
  Layers,
  Loader2,
  Minus,
  Plus,
  Printer,
  RefreshCw,
  RotateCcw,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  PaperSizePreset,
  PrinterCalibrationProfile,
  PrinterInfo,
  PrinterPoolConfig,
  PrintFitMode,
  PrintJobConfig,
  PrintMediaType,
  PrintOrientation,
} from "../types/chroma";

interface PrintModalProps {
  defaultPrinterName: string;
  defaultPaperSize: string;
  hasActiveOverlays: boolean;
  targetLabel: string;
  onPrint: (job: PrintJobConfig, includeOverlays: boolean) => Promise<void>;
  onPreviewPrintFile: (
    job: PrintJobConfig,
    includeOverlays: boolean
  ) => Promise<void>;
  onOpenLastPrintPreview: (job: PrintJobConfig) => Promise<void>;
  onOpenPrintQueue?: () => void;
  onStatusToast?: (msg: string, isError?: boolean) => void;
  onClose: () => void;
}

export const PrintModal: React.FC<PrintModalProps> = ({
  defaultPrinterName,
  defaultPaperSize,
  hasActiveOverlays,
  targetLabel,
  onPrint,
  onPreviewPrintFile,
  onOpenLastPrintPreview,
  onOpenPrintQueue,
  onStatusToast,
  onClose,
}) => {
  const [printers, setPrinters] = useState<PrinterInfo[]>([]);
  const [loadingPrinters, setLoadingPrinters] = useState<boolean>(true);
  const [printerError, setPrinterError] = useState<string | null>(null);
  const [poolConfig, setPoolConfig] = useState<PrinterPoolConfig>({
    enabledPrinters: [],
    loadBalanceEnabled: false,
  });
  const [printerProfiles, setPrinterProfiles] = useState<
    PrinterCalibrationProfile[]
  >([]);

  const [printerName, setPrinterName] = useState<string>(defaultPrinterName);
  const [paperSize, setPaperSize] = useState<PaperSizePreset>(
    (["4x6", "5x7", "6x8", "a4", "letter", "printer_default"].includes(
      defaultPaperSize
    )
      ? defaultPaperSize
      : "4x6") as PaperSizePreset
  );
  const [fitMode, setFitMode] = useState<PrintFitMode>("fill_borderless");
  const [mediaType, setMediaType] = useState<PrintMediaType>("auto_photo");
  const [orientation, setOrientation] = useState<PrintOrientation>("auto");
  const [copies, setCopies] = useState<number>(1);
  const [includeOverlays, setIncludeOverlays] =
    useState<boolean>(hasActiveOverlays);
  const [submitting, setSubmitting] = useState<boolean>(false);
  const [previewing, setPreviewing] = useState<boolean>(false);

  const refreshPrinters = useCallback(async () => {
    setLoadingPrinters(true);
    setPrinterError(null);
    try {
      const [list, snap] = await Promise.all([
        chromaApi.listPrinters(),
        chromaApi.getPrintQueueSnapshot().catch(() => null),
      ]);
      setPrinters(list);
      if (snap) {
        setPoolConfig(snap.poolConfig);
        setPrinterProfiles(snap.printerProfiles);
      }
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
  }, [defaultPrinterName]);

  useEffect(() => {
    void refreshPrinters();
  }, [refreshPrinters]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  const buildJob = (): PrintJobConfig => ({
    printerName,
    paperSize,
    fitMode,
    orientation,
    copies,
    mediaType,
  });

  const handleOpenDriverProperties = async () => {
    if (!printerName.trim()) return;
    try {
      await chromaApi.openPrinterDriverProperties(printerName);
    } catch (err) {
      onStatusToast?.(String(err), true);
    }
  };

  const handlePreviewFile = async () => {
    setPreviewing(true);
    try {
      await onPreviewPrintFile(buildJob(), includeOverlays);
      onClose();
    } finally {
      setPreviewing(false);
    }
  };

  const handleOpenLastFile = async () => {
    setPreviewing(true);
    try {
      await onOpenLastPrintPreview(buildJob());
      onClose();
    } finally {
      setPreviewing(false);
    }
  };

  const canSubmitPrint =
    Boolean(printerName.trim()) ||
    (poolConfig.loadBalanceEnabled && poolConfig.enabledPrinters.length > 0);

  const activeTrayProfile = printerProfiles.find(
    (p) => p.printerName.toLowerCase() === printerName.toLowerCase()
  );

  const handleTogglePoolPrinter = async (target: string) => {
    const exists = poolConfig.enabledPrinters.some(
      (p) => p.toLowerCase() === target.toLowerCase()
    );
    const nextEnabled = exists
      ? poolConfig.enabledPrinters.filter(
          (p) => p.toLowerCase() !== target.toLowerCase()
        )
      : [...poolConfig.enabledPrinters, target];
    const nextPool: PrinterPoolConfig = {
      enabledPrinters: nextEnabled,
      loadBalanceEnabled:
        nextEnabled.length >= 2 ? poolConfig.loadBalanceEnabled : false,
    };
    try {
      const snap = await chromaApi.updatePrinterPoolConfig(nextPool);
      setPoolConfig(snap.poolConfig);
      setPrinterProfiles(snap.printerProfiles);
    } catch (err) {
      onStatusToast?.(String(err), true);
    }
  };

  const handleToggleLoadBalance = async (enabled: boolean) => {
    const nextPool: PrinterPoolConfig = {
      ...poolConfig,
      loadBalanceEnabled: enabled,
    };
    try {
      const snap = await chromaApi.updatePrinterPoolConfig(nextPool);
      setPoolConfig(snap.poolConfig);
      setPrinterProfiles(snap.printerProfiles);
    } catch (err) {
      onStatusToast?.(String(err), true);
    }
  };

  const handleRefillActiveTray = async () => {
    if (!printerName.trim()) return;
    try {
      await chromaApi.refillPrinterTray(printerName);
      const snap = await chromaApi.getPrintQueueSnapshot();
      setPrinterProfiles(snap.printerProfiles);
      onStatusToast?.(`Refilled paper tray for ${printerName}`);
    } catch (err) {
      onStatusToast?.(String(err), true);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!canSubmitPrint) return;
    setSubmitting(true);
    try {
      await onPrint(buildJob(), includeOverlays);
      onClose();
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-[1.5px] flex items-center justify-center p-3"
    >
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-[392px] max-h-[90vh] flex flex-col bg-[#222227] border border-[#3c3c45] rounded-xl shadow-[0_22px_54px_rgba(0,0,0,0.75)] overflow-hidden"
      >
        <div className="flex items-center justify-between gap-2 px-3.5 py-2.5 bg-[#19191d] border-b border-[#303037] shrink-0">
          <div className="flex items-center gap-1.5 min-w-0">
            <Printer className="w-3.5 h-3.5 text-[#6cb2ff] shrink-0" />
            <h2
              title={targetLabel}
              className="text-[12.5px] font-semibold text-[#ebebef] truncate"
            >
              Direct Print — {targetLabel}
            </h2>
            <span className="px-1.5 py-0.2 rounded bg-[#232b38] border border-[#36445c] text-[9.5px] font-medium text-[#a9c8f5] shrink-0">
              {fitMode === "fill_borderless" ? "Borderless" : "Fit"} ·{" "}
              {paperSize.toUpperCase()}
            </span>
          </div>
          <button
            type="button"
            onClick={onClose}
            title="Close (Esc)"
            className="p-1 rounded-md hover:bg-[#2f2f37] text-[#a8a8b2] hover:text-white cursor-pointer shrink-0"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>

        <div className="p-3 space-y-2.5 text-[11px] overflow-y-auto">
          {/* OS Printer Dropdown + Native Driver Properties */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between">
              <span className="text-[#dcdcdc] font-medium">Printer</span>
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

            <button
              type="button"
              disabled={!printerName.trim()}
              onClick={() => void handleOpenDriverProperties()}
              title="Launch Windows Printing Preferences to inspect Photo Paper Type & Borderless settings"
              className="w-full flex items-center justify-center gap-1.5 py-1.5 px-2.5 rounded bg-[#1b2736] hover:bg-[#233447] disabled:opacity-45 border border-[#2f4c6e] text-[#b8dbff] font-medium text-[11px] cursor-pointer transition-colors"
            >
              <SlidersHorizontal className="w-3.5 h-3.5 shrink-0" />
              <span>Printer Driver Properties</span>
              <ExternalLink className="w-3 h-3 opacity-80 shrink-0" />
            </button>

            {/* Paper Tray Sheet Counter */}
            {printerName.trim() && (
              <div className="flex items-center justify-between gap-2 px-2 py-1.5 rounded bg-[#181818] border border-[#323232] text-[10.5px]">
                <span className="text-[#cfcfcf] tabular-nums">
                  Paper Tray:{" "}
                  <strong
                    className={
                      activeTrayProfile &&
                      activeTrayProfile.trayCapacity > 0 &&
                      activeTrayProfile.remainingSheets < 5
                        ? "text-[#ffb870]"
                        : "text-[#89f0c2]"
                    }
                  >
                    {activeTrayProfile
                      ? `${activeTrayProfile.remainingSheets} / ${activeTrayProfile.trayCapacity}`
                      : "50 / 50"}{" "}
                    sheets
                  </strong>
                </span>
                <button
                  type="button"
                  onClick={() => void handleRefillActiveTray()}
                  className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#24362b] hover:bg-[#2d4537] border border-[#396249] text-[#9ef0c6] font-medium cursor-pointer"
                >
                  <RotateCcw className="w-2.5 h-2.5" />
                  <span>Refilled Tray</span>
                </button>
              </div>
            )}

            {/* Multi-Printer Load Balancing */}
            {printers.length >= 2 && (
              <div className="p-2 rounded bg-[#191f27] border border-[#2e435c] space-y-1.5">
                <div className="flex items-center justify-between">
                  <span className="text-[10.5px] font-semibold text-[#d6e9ff]">
                    Dual / Multi-Printer Pool
                  </span>
                  <label className="flex items-center gap-1.5 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={poolConfig.loadBalanceEnabled}
                      disabled={poolConfig.enabledPrinters.length < 2}
                      onChange={(e) =>
                        void handleToggleLoadBalance(e.target.checked)
                      }
                      className="accent-[#2680eb]"
                    />
                    <span className="text-[10.5px] font-medium text-[#9ef0c6]">
                      Load Balance
                    </span>
                  </label>
                </div>
                <div className="max-h-[96px] overflow-y-auto space-y-1">
                  {printers.map((p) => {
                    const checked = poolConfig.enabledPrinters.some(
                      (en) => en.toLowerCase() === p.name.toLowerCase()
                    );
                    return (
                      <label
                        key={p.name}
                        className="flex items-center gap-1.5 text-[10.5px] text-[#dcdcdc] cursor-pointer"
                      >
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() => void handleTogglePoolPrinter(p.name)}
                          className="accent-[#2680eb]"
                        />
                        <span className="truncate">{p.name}</span>
                      </label>
                    );
                  })}
                </div>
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
                Fill / Borderless (Full Bleed)
              </option>
              <option value="fit">Fit (Preserve full image)</option>
            </select>
          </div>

          {/* Paper / Media Type */}
          <div className="grid grid-cols-[92px_1fr] items-center gap-2">
            <span className="text-[#cfcfcf]">Paper Type</span>
            <select
              value={mediaType}
              onChange={(e) => setMediaType(e.target.value as PrintMediaType)}
              className="px-2 py-1.5 rounded bg-[#171717] border border-[#3a3a3a] text-[#ebebeb]"
            >
              <option value="auto_photo">Auto Photo Paper (Glossy LUT)</option>
              <option value="photo_glossy">Photo Paper Glossy</option>
              <option value="photo_high_gloss">Ultra / High Gloss Photo</option>
              <option value="photo_semi_gloss">Photo Paper Semi-Gloss</option>
              <option value="photo_matte">Photo Paper Matte</option>
              <option value="driver_default">Use Saved Driver Media</option>
              <option value="plain">Plain Paper</option>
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
          {hasActiveOverlays && (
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
          )}

          {/* In-App Print Sheet Preview Actions */}
          <div className="flex items-center gap-1.5 pt-1.5 border-t border-[#323232]">
            <button
              type="button"
              disabled={submitting || previewing}
              onClick={() => void handlePreviewFile()}
              title="Open in-app Print Sheet Preview with 3mm Bleed Guide and App-Display comparison"
              className="flex-1 flex items-center justify-center gap-1.5 py-1.5 px-2 rounded-lg bg-[#263445] hover:bg-[#304258] disabled:opacity-50 border border-[#3d5a7d] text-[#d6eaff] text-[10.5px] font-semibold cursor-pointer"
            >
              {previewing ? (
                <Loader2 className="w-3.5 h-3.5 text-[#8bc2ff] animate-spin shrink-0" />
              ) : (
                <Eye className="w-3.5 h-3.5 text-[#8bc2ff] shrink-0" />
              )}
              <span>{previewing ? "Rendering..." : "Preview Print File"}</span>
            </button>
            <button
              type="button"
              disabled={previewing}
              onClick={() => void handleOpenLastFile()}
              title="Open the most recently generated print file inside ChromaBridge"
              className="flex items-center justify-center gap-1.5 py-1.5 px-2.5 rounded bg-[#2b2b2b] hover:bg-[#373737] border border-[#444444] text-[#dcdcdc] text-[10.5px] font-medium cursor-pointer"
            >
              <History className="w-3.5 h-3.5 text-[#b5b5b5] shrink-0" />
              <span>Last Print</span>
            </button>
          </div>
        </div>

        <div className="flex items-center justify-between gap-1.5 px-3 py-2 bg-[#1d1d1d] border-t border-[#333333] shrink-0">
          {onOpenPrintQueue ? (
            <button
              type="button"
              onClick={() => {
                onClose();
                onOpenPrintQueue();
              }}
              className="flex items-center gap-1 px-2 py-1 rounded bg-[#262626] hover:bg-[#323232] border border-[#3d3d3d] text-[#cfe4ff] text-[10.5px] font-medium cursor-pointer"
            >
              <Layers className="w-3 h-3 text-[#75b8ff]" />
              <span>Queue & Calibration</span>
            </button>
          ) : (
            <div />
          )}
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={onClose}
              className="px-2.5 py-1 rounded bg-[#2d2d2d] hover:bg-[#383838] text-[#d6d6d6] text-[11px] cursor-pointer"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={submitting || !canSubmitPrint}
              className="flex items-center gap-1.5 px-3 py-1 rounded-lg bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-45 text-white font-semibold text-[11px] cursor-pointer"
            >
              {submitting ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Printer className="w-3.5 h-3.5" />
              )}
              <span>{submitting ? "Queuing..." : "Print Now"}</span>
            </button>
          </div>
        </div>
      </form>
    </div>
  );
};
