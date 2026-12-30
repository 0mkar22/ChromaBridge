import React, { useEffect, useState } from "react";
import {
  AlertTriangle,
  Ban,
  CheckCircle2,
  Clock,
  Layers,
  Loader2,
  Printer,
  RefreshCw,
  RotateCcw,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  PrinterCalibrationProfile,
  PrinterInfo,
  PrinterPoolConfig,
  PrintMediaType,
  PrintQueueJob,
  PrintQueueSnapshot,
} from "../types/chroma";

interface PrintQueueDrawerProps {
  open: boolean;
  snapshot: PrintQueueSnapshot;
  onSnapshotChange: (next: PrintQueueSnapshot) => void;
  onClose: () => void;
  onStatusToast: (msg: string, isError?: boolean) => void;
}

function defaultProfileFor(name: string): PrinterCalibrationProfile {
  return {
    printerName: name,
    brightnessTrim: 0,
    contrastTrim: 0,
    temperatureTrim: 0,
    tintTrim: 0,
    mediaTypeOverride: null,
    trayCapacity: 50,
    remainingSheets: 50,
  };
}

export const PrintQueueDrawer: React.FC<PrintQueueDrawerProps> = ({
  open,
  snapshot,
  onSnapshotChange,
  onClose,
  onStatusToast,
}) => {
  const [printers, setPrinters] = useState<PrinterInfo[]>([]);
  const [calibratingPrinter, setCalibratingPrinter] = useState<string | null>(
    null
  );
  const [draftProfile, setDraftProfile] =
    useState<PrinterCalibrationProfile | null>(null);
  const [busyActionId, setBusyActionId] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    chromaApi
      .listPrinters()
      .then(setPrinters)
      .catch(() => {});
    chromaApi
      .getPrintQueueSnapshot()
      .then(onSnapshotChange)
      .catch(() => {});
  }, [open, onSnapshotChange]);

  if (!open) return null;

  const { jobs, poolConfig, printerProfiles, counts } = snapshot;

  const getProfile = (name: string): PrinterCalibrationProfile =>
    printerProfiles.find(
      (p) => p.printerName.toLowerCase() === name.toLowerCase()
    ) ?? defaultProfileFor(name);

  const trackedPrinterNames = Array.from(
    new Set([
      ...poolConfig.enabledPrinters,
      ...printers.map((p) => p.name),
      ...printerProfiles.map((p) => p.printerName),
    ])
  ).filter((n) => n.trim().length > 0);

  const handleTogglePoolPrinter = async (name: string) => {
    const exists = poolConfig.enabledPrinters.some(
      (p) => p.toLowerCase() === name.toLowerCase()
    );
    const nextList = exists
      ? poolConfig.enabledPrinters.filter(
          (p) => p.toLowerCase() !== name.toLowerCase()
        )
      : [...poolConfig.enabledPrinters, name];
    const nextPool: PrinterPoolConfig = {
      enabledPrinters: nextList,
      loadBalanceEnabled:
        nextList.length >= 2 ? poolConfig.loadBalanceEnabled : false,
    };
    try {
      const updated = await chromaApi.updatePrinterPoolConfig(nextPool);
      onSnapshotChange(updated);
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  const handleToggleLoadBalance = async (enabled: boolean) => {
    const nextPool: PrinterPoolConfig = {
      ...poolConfig,
      loadBalanceEnabled: enabled,
    };
    try {
      const updated = await chromaApi.updatePrinterPoolConfig(nextPool);
      onSnapshotChange(updated);
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  const handleRefillTray = async (printerName: string) => {
    try {
      await chromaApi.refillPrinterTray(printerName);
      const snap = await chromaApi.getPrintQueueSnapshot();
      onSnapshotChange(snap);
      onStatusToast(`Refilled paper tray for ${printerName}`);
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  const handleTrayCapacityChange = async (
    printerName: string,
    capacity: number
  ) => {
    const clamped = Math.max(0, Math.min(2000, Math.round(capacity || 0)));
    try {
      await chromaApi.setPrinterTrayCapacity(printerName, clamped, false);
      const snap = await chromaApi.getPrintQueueSnapshot();
      onSnapshotChange(snap);
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  const openCalibrationEditor = (printerName: string) => {
    if (calibratingPrinter === printerName) {
      setCalibratingPrinter(null);
      setDraftProfile(null);
      return;
    }
    setCalibratingPrinter(printerName);
    setDraftProfile({ ...getProfile(printerName) });
  };

  const handleSaveCalibration = async () => {
    if (!draftProfile) return;
    try {
      await chromaApi.savePrinterCalibration(draftProfile);
      const snap = await chromaApi.getPrintQueueSnapshot();
      onSnapshotChange(snap);
      onStatusToast(`Saved calibration profile for ${draftProfile.printerName}`);
      setCalibratingPrinter(null);
      setDraftProfile(null);
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  const handleRetry = async (job: PrintQueueJob) => {
    setBusyActionId(job.id);
    try {
      await chromaApi.retryPrintJob(job.id);
      const snap = await chromaApi.getPrintQueueSnapshot();
      onSnapshotChange(snap);
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setBusyActionId(null);
    }
  };

  const handleReprint = async (job: PrintQueueJob) => {
    setBusyActionId(job.id);
    try {
      const cloned = await chromaApi.reprintCompletedJob(job.id);
      const snap = await chromaApi.getPrintQueueSnapshot();
      onSnapshotChange(snap);
      onStatusToast(`Queued reprint on ${cloned.targetPrinter}`);
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setBusyActionId(null);
    }
  };

  const handleCancelJob = async (jobId?: string) => {
    try {
      const count = await chromaApi.cancelPendingPrintJobs(jobId ?? null);
      const snap = await chromaApi.getPrintQueueSnapshot();
      onSnapshotChange(snap);
      if (!jobId && count > 0) {
        onStatusToast(`Cancelled ${count} pending print job(s)`);
      }
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  const handleClearCompleted = async () => {
    try {
      await chromaApi.clearCompletedPrintJobs();
      const snap = await chromaApi.getPrintQueueSnapshot();
      onSnapshotChange(snap);
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  return (
    <div className="fixed inset-y-[48px] right-0 z-40 w-[376px] max-w-[95vw] bg-[#202020] border-l border-[#383838] shadow-[-12px_0_32px_rgba(0,0,0,0.65)] flex flex-col select-none">
      {/* Drawer Header */}
      <div className="px-3 py-2.5 bg-[#191919] border-b border-[#323232] flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <Layers className="w-4 h-4 text-[#75b8ff] shrink-0" />
          <h2 className="text-[12.5px] font-semibold text-[#f0f0f0] truncate">
            Print Queue & Printer Pool
          </h2>
        </div>
        <button
          type="button"
          onClick={onClose}
          title="Close Print Queue Drawer"
          className="p-1 rounded hover:bg-[#2f2f2f] text-[#b0b0b0] hover:text-white cursor-pointer"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* Multi-Printer Load Balancing & Paper-Tray Tracker Section */}
      <div className="p-3 bg-[#1c1c1c] border-b border-[#303030] space-y-2.5 text-[11px] shrink-0 max-h-[48%] overflow-y-auto">
        <div className="flex items-center justify-between gap-2">
          <span className="font-semibold text-[#e6e6e6]">
            Multi-Printer Load Balancing
          </span>
          <label className="flex items-center gap-1.5 cursor-pointer">
            <input
              type="checkbox"
              checked={poolConfig.loadBalanceEnabled}
              disabled={poolConfig.enabledPrinters.length < 2}
              onChange={(e) => void handleToggleLoadBalance(e.target.checked)}
              className="accent-[#2680eb]"
            />
            <span
              className={`text-[10.5px] font-medium ${
                poolConfig.loadBalanceEnabled &&
                poolConfig.enabledPrinters.length >= 2
                  ? "text-[#89f0c2]"
                  : "text-[#a8a8a8]"
              }`}
            >
              Load Balance
            </span>
          </label>
        </div>

        {trackedPrinterNames.length === 0 ? (
          <div className="px-2.5 py-2 rounded bg-[#161616] border border-[#2f2f2f] text-[10.5px] text-[#a4a4a4]">
            No OS printers detected yet. Connect a printer to configure paper
            trays and load balancing.
          </div>
        ) : (
          <div className="space-y-1.5">
            {trackedPrinterNames.map((pName) => {
              const osPrinter = printers.find(
                (p) => p.name.toLowerCase() === pName.toLowerCase()
              );
              const prof = getProfile(pName);
              const enabledInPool = poolConfig.enabledPrinters.some(
                (p) => p.toLowerCase() === pName.toLowerCase()
              );
              const lowPaper =
                prof.trayCapacity > 0 && prof.remainingSheets < 5;
              const pct =
                prof.trayCapacity > 0
                  ? Math.min(
                      100,
                      Math.round(
                        (prof.remainingSheets / prof.trayCapacity) * 100
                      )
                    )
                  : 100;

              return (
                <div
                  key={pName}
                  className={`rounded border p-2 space-y-1.5 ${
                    lowPaper
                      ? "bg-[#2c1f19] border-[#7a4b2a]"
                      : enabledInPool
                      ? "bg-[#1a2430] border-[#315073]"
                      : "bg-[#171717] border-[#2e2e2e]"
                  }`}
                >
                  <div className="flex items-center justify-between gap-1.5">
                    <label className="flex items-center gap-1.5 min-w-0 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={enabledInPool}
                        onChange={() => void handleTogglePoolPrinter(pName)}
                        className="accent-[#2680eb] shrink-0"
                      />
                      <Printer className="w-3.5 h-3.5 text-[#8bc2ff] shrink-0" />
                      <span className="font-medium text-[#efefef] truncate">
                        {pName}
                      </span>
                    </label>

                    <div className="flex items-center gap-1 shrink-0">
                      {osPrinter?.isOffline && (
                        <span className="px-1.5 py-0.5 rounded bg-[#3f2a1d] text-[#ffbe85] text-[9.5px] font-medium">
                          Offline
                        </span>
                      )}
                      <button
                        type="button"
                        onClick={() => openCalibrationEditor(pName)}
                        title="Per-printer color trim & media calibration (printer_calibrations.json)"
                        className={`p-1 rounded border text-[10px] cursor-pointer ${
                          calibratingPrinter === pName
                            ? "bg-[#2680eb] border-[#3d91f5] text-white"
                            : "bg-[#252525] hover:bg-[#313131] border-[#3c3c3c] text-[#cccccc]"
                        }`}
                      >
                        <SlidersHorizontal className="w-3 h-3" />
                      </button>
                    </div>
                  </div>

                  {/* Paper Sheet Counter & Refilled Tray Reset */}
                  <div className="flex items-center justify-between gap-2 text-[10.5px]">
                    <div className="flex items-center gap-1.5 min-w-0">
                      {lowPaper && (
                        <AlertTriangle className="w-3.5 h-3.5 text-[#ffaa5e] shrink-0" />
                      )}
                      <span
                        className={`font-semibold tabular-nums ${
                          lowPaper ? "text-[#ffc48a]" : "text-[#d6d6d6]"
                        }`}
                      >
                        {prof.trayCapacity > 0
                          ? `${prof.remainingSheets} / ${prof.trayCapacity} sheets`
                          : "Tray tracking off"}
                      </span>
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      <input
                        type="number"
                        min={0}
                        max={2000}
                        value={prof.trayCapacity}
                        onChange={(e) =>
                          void handleTrayCapacityChange(
                            pName,
                            Number(e.target.value)
                          )
                        }
                        title="Paper tray capacity (sheets)"
                        className="w-12 px-1.5 py-0.5 rounded bg-[#121212] border border-[#3a3a3a] text-[#ebebeb] text-right tabular-nums text-[10.5px]"
                      />
                      <button
                        type="button"
                        onClick={() => void handleRefillTray(pName)}
                        title="Reset remaining sheet count to full tray capacity"
                        className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#26382d] hover:bg-[#304a3a] border border-[#3b664b] text-[#9ef0c6] font-medium text-[10px] cursor-pointer"
                      >
                        <RotateCcw className="w-2.5 h-2.5" />
                        <span>Refilled Tray</span>
                      </button>
                    </div>
                  </div>

                  {prof.trayCapacity > 0 && (
                    <div className="h-1.5 w-full rounded-full bg-[#111111] overflow-hidden">
                      <div
                        style={{ width: `${pct}%` }}
                        className={`h-full transition-all ${
                          lowPaper ? "bg-[#f29438]" : "bg-[#2d9d78]"
                        }`}
                      />
                    </div>
                  )}

                  {/* Per-Printer Calibration Profile Inline Editor */}
                  {calibratingPrinter === pName && draftProfile && (
                    <div className="pt-2 mt-1.5 border-t border-[#323232] space-y-1.5 text-[10.5px]">
                      <div className="flex items-center justify-between">
                        <span className="font-semibold text-[#d9ecff]">
                          Unit Calibration Profile
                        </span>
                        <button
                          type="button"
                          onClick={() =>
                            setDraftProfile({
                              ...draftProfile,
                              brightnessTrim: 0,
                              contrastTrim: 0,
                              temperatureTrim: 0,
                              tintTrim: 0,
                              mediaTypeOverride: null,
                            })
                          }
                          className="text-[10px] text-[#9cc9ff] hover:underline cursor-pointer"
                        >
                          Reset Neutral
                        </button>
                      </div>

                      {(
                        [
                          ["Brightness", "brightnessTrim"],
                          ["Contrast", "contrastTrim"],
                          ["Warmth", "temperatureTrim"],
                          ["Tint", "tintTrim"],
                        ] as const
                      ).map(([lbl, field]) => (
                        <div
                          key={field}
                          className="grid grid-cols-[66px_1fr_34px] items-center gap-1.5"
                        >
                          <span className="text-[#c6c6c6]">{lbl}</span>
                          <input
                            type="range"
                            min={-20}
                            max={20}
                            step={1}
                            value={draftProfile[field]}
                            onChange={(e) =>
                              setDraftProfile({
                                ...draftProfile,
                                [field]: Number(e.target.value),
                              })
                            }
                            className="accent-[#2680eb]"
                          />
                          <span className="text-right tabular-nums text-[#e2e2e2]">
                            {draftProfile[field] > 0
                              ? `+${draftProfile[field]}`
                              : draftProfile[field]}
                          </span>
                        </div>
                      ))}

                      <div className="grid grid-cols-[66px_1fr] items-center gap-1.5">
                        <span className="text-[#c6c6c6]">Media</span>
                        <select
                          value={draftProfile.mediaTypeOverride ?? ""}
                          onChange={(e) =>
                            setDraftProfile({
                              ...draftProfile,
                              mediaTypeOverride: (e.target.value ||
                                null) as PrintMediaType | null,
                            })
                          }
                          className="px-1.5 py-1 rounded bg-[#141414] border border-[#3a3a3a] text-[#ebebeb] text-[10.5px]"
                        >
                          <option value="">Use Job Paper Type</option>
                          <option value="auto_photo">Auto Photo Paper</option>
                          <option value="photo_glossy">Photo Glossy</option>
                          <option value="photo_high_gloss">
                            High Gloss Photo
                          </option>
                          <option value="photo_semi_gloss">
                            Photo Semi-Gloss
                          </option>
                          <option value="photo_matte">Photo Matte</option>
                          <option value="driver_default">Driver Saved</option>
                        </select>
                      </div>

                      <div className="flex justify-end gap-1.5 pt-1">
                        <button
                          type="button"
                          onClick={() => {
                            setCalibratingPrinter(null);
                            setDraftProfile(null);
                          }}
                          className="px-2 py-1 rounded bg-[#2a2a2a] hover:bg-[#353535] text-[#d0d0d0] cursor-pointer"
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          onClick={() => void handleSaveCalibration()}
                          className="px-2.5 py-1 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white font-semibold cursor-pointer"
                        >
                          Save Profile
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Queue Action Strip */}
      <div className="px-3 py-2 bg-[#1a1a1a] border-b border-[#2e2e2e] flex items-center justify-between gap-2 text-[10.5px] shrink-0">
        <div className="flex items-center gap-2 text-[#cfcfcf] tabular-nums">
          <span>Active: {counts.printing + counts.queued}</span>
          <span>·</span>
          <span>Done: {counts.completed}</span>
          {counts.failed > 0 && (
            <>
              <span>·</span>
              <span className="text-[#ff9499] font-semibold">
                Failed: {counts.failed}
              </span>
            </>
          )}
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            disabled={counts.queued === 0}
            onClick={() => void handleCancelJob()}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#2b2223] hover:bg-[#3b2b2d] disabled:opacity-35 border border-[#5c363a] text-[#ffb8bc] font-medium cursor-pointer"
          >
            <Ban className="w-3 h-3" />
            <span>Cancel Pending</span>
          </button>
          <button
            type="button"
            disabled={counts.completed === 0}
            onClick={() => void handleClearCompleted()}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#272727] hover:bg-[#333333] disabled:opacity-35 border border-[#3d3d3d] text-[#d6d6d6] font-medium cursor-pointer"
          >
            <Trash2 className="w-3 h-3" />
            <span>Clear Completed</span>
          </button>
        </div>
      </div>

      {/* Job List */}
      <div className="flex-1 overflow-y-auto p-2.5 space-y-2">
        {jobs.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-center px-5 py-8 text-[#9e9e9e] space-y-1.5">
            <Printer className="w-7 h-7 text-[#5e5e5e]" />
            <p className="text-[11.5px] font-medium text-[#cfcfcf]">
              No print jobs in queue
            </p>
            <p className="text-[10.5px]">
              Jobs sent from Edit, Live Capture, or Photo Booth appear here with
              status, retry, and one-click reprint controls.
            </p>
          </div>
        ) : (
          jobs.map((job) => {
            const isBusy = busyActionId === job.id;
            return (
              <div
                key={job.id}
                className={`rounded border p-2 flex gap-2.5 items-start ${
                  job.status === "failed"
                    ? "bg-[#2c1c1e] border-[#78363d]"
                    : job.status === "printing"
                    ? "bg-[#1a2636] border-[#356296]"
                    : "bg-[#181818] border-[#303030]"
                }`}
              >
                <div className="w-12 h-14 rounded bg-[#101010] border border-[#2c2c2c] overflow-hidden shrink-0 flex items-center justify-center">
                  {job.thumbDataUrl ? (
                    <img
                      src={job.thumbDataUrl}
                      alt={job.label}
                      className="w-full h-full object-cover"
                    />
                  ) : (
                    <Printer className="w-4 h-4 text-[#666666]" />
                  )}
                </div>

                <div className="flex-1 min-w-0 space-y-1">
                  <div className="flex items-center justify-between gap-1.5">
                    <span className="text-[11.5px] font-semibold text-[#f0f0f0] truncate">
                      {job.label}
                    </span>
                    <span className="text-[10px] text-[#9e9e9e] tabular-nums shrink-0">
                      {job.updatedAt}
                    </span>
                  </div>

                  <div className="flex items-center flex-wrap gap-1.5 text-[10px] text-[#bdbdbd] tabular-nums">
                    <span className="truncate max-w-[155px] text-[#cfe4ff]">
                      {job.targetPrinter}
                    </span>
                    <span>·</span>
                    <span>{job.copies}x</span>
                    <span>·</span>
                    <span className="uppercase">{job.paperSize}</span>
                  </div>

                  {job.errorReason && (
                    <p className="text-[10px] text-[#ffb3b8] leading-snug break-words">
                      {job.errorReason}
                    </p>
                  )}

                  <div className="flex items-center justify-between gap-1.5 pt-0.5">
                    {job.status === "queued" && (
                      <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#2a2a2a] text-[#dcdcdc] text-[10px] font-medium">
                        <Clock className="w-3 h-3 text-[#b8b8b8]" />
                        <span>Queued</span>
                      </span>
                    )}
                    {job.status === "printing" && (
                      <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#2680eb]/25 text-[#99ccff] text-[10px] font-semibold">
                        <Loader2 className="w-3 h-3 animate-spin" />
                        <span>Printing</span>
                      </span>
                    )}
                    {job.status === "completed" && (
                      <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#183b2c] text-[#89f0c2] text-[10px] font-semibold">
                        <CheckCircle2 className="w-3 h-3" />
                        <span>Completed</span>
                      </span>
                    )}
                    {job.status === "failed" && (
                      <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#4b2024] text-[#ffb3b8] text-[10px] font-semibold">
                        <AlertTriangle className="w-3 h-3" />
                        <span>Failed</span>
                      </span>
                    )}

                    <div className="flex items-center gap-1">
                      {job.status === "queued" && (
                        <button
                          type="button"
                          onClick={() => void handleCancelJob(job.id)}
                          className="px-2 py-0.5 rounded bg-[#2e2324] hover:bg-[#3d2c2e] border border-[#5a393d] text-[#ffb8bc] text-[10px] font-medium cursor-pointer"
                        >
                          Cancel
                        </button>
                      )}
                      {job.status === "failed" && (
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleRetry(job)}
                          className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-50 text-white text-[10px] font-semibold cursor-pointer"
                        >
                          <RefreshCw className="w-2.5 h-2.5" />
                          <span>Retry</span>
                        </button>
                      )}
                      {(job.status === "completed" ||
                        job.status === "failed") && (
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleReprint(job)}
                          className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#292929] hover:bg-[#363636] disabled:opacity-50 border border-[#424242] text-[#e6e6e6] text-[10px] font-medium cursor-pointer"
                        >
                          <Printer className="w-2.5 h-2.5" />
                          <span>Reprint</span>
                        </button>
                      )}
                    </div>
                  </div>
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
