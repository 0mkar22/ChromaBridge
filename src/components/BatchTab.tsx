import React, { useEffect, useState } from "react";
import {
  CheckCircle2,
  ExternalLink,
  FolderOpen,
  Frame,
  Play,
  Square,
  AlertCircle,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  AdaptiveStyle,
  BatchExportFormat,
  BatchProgressEvent,
  BatchScanResult,
  BatchSummary,
  CustomLutMeta,
  CustomPreset,
  FineTuneParams,
  FormatFilter,
  OverlayConfig,
  ReferenceAnalysisPayload,
  SavedLookMeta,
} from "../types/chroma";

interface BatchTabProps {
  externalSourceDir?: string | null;
  fineTune: FineTuneParams;
  activeAdaptiveStyle: AdaptiveStyle;
  adaptiveSkinProtection: number;
  activeReference: ReferenceAnalysisPayload | null;
  refColorMatch: number;
  refToneMatch: number;
  refSkinProtection: number;
  savedLooks: SavedLookMeta[];
  customLuts: CustomLutMeta[];
  selectedCustomLutId: string | null;
  customPresets: CustomPreset[];
  activePresetId: string | null;
  onApplyCustomPreset: (preset: CustomPreset) => void;
  onImportCustomLut: () => void;
  overlayConfig: OverlayConfig;
  onOpenOverlayDrawer: () => void;
  onSpotCheckFile: (path: string) => void;
  onStatusToast: (msg: string, isError?: boolean) => void;
}

export const BatchTab: React.FC<BatchTabProps> = ({
  externalSourceDir,
  fineTune,
  activeAdaptiveStyle,
  adaptiveSkinProtection,
  activeReference,
  refColorMatch,
  refToneMatch,
  refSkinProtection,
  savedLooks,
  customLuts,
  selectedCustomLutId,
  customPresets,
  activePresetId,
  onApplyCustomPreset,
  onImportCustomLut,
  overlayConfig,
  onOpenOverlayDrawer,
  onSpotCheckFile,
  onStatusToast,
}) => {
  const [sourceDir, setSourceDir] = useState<string>(externalSourceDir ?? "");
  const [customOutputDir, setCustomOutputDir] = useState<string>("");
  const [filter, setFilter] = useState<FormatFilter>("all");
  const [includeSubfolders, setIncludeSubfolders] = useState<boolean>(false);

  const [scanResult, setScanResult] = useState<BatchScanResult | null>(null);
  const [scanning, setScanning] = useState<boolean>(false);
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [spotCheckedPath, setSpotCheckedPath] = useState<string | null>(null);

  const [strategyMode, setStrategyMode] = useState<
    "adaptive_per_image" | "reference_match" | "custom_lut"
  >("adaptive_per_image");
  const [batchAdaptiveStyle, setBatchAdaptiveStyle] =
    useState<AdaptiveStyle>(activeAdaptiveStyle);
  const [selectedLookId, setSelectedLookId] = useState<string>("");
  const [batchLutId, setBatchLutId] = useState<string>(
    selectedCustomLutId ?? ""
  );

  const [exportFormat, setExportFormat] =
    useState<BatchExportFormat>("keep_original");
  const [jpegQuality, setJpegQuality] = useState<number>(95);

  const [running, setRunning] = useState<boolean>(false);
  const [progress, setProgress] = useState<BatchProgressEvent | null>(null);
  const [summary, setSummary] = useState<BatchSummary | null>(null);
  const [showSkipped, setShowSkipped] = useState<boolean>(false);

  // Keep batch adaptive style & custom LUT synced when user switches looks or presets
  useEffect(() => {
    setBatchAdaptiveStyle(activeAdaptiveStyle);
  }, [activeAdaptiveStyle]);

  useEffect(() => {
    if (selectedCustomLutId) {
      setBatchLutId(selectedCustomLutId);
    } else if (!batchLutId && customLuts.length > 0) {
      setBatchLutId(customLuts[0].id);
    }
  }, [selectedCustomLutId, customLuts]);

  // Sync external folder opened from Top Bar "Open Folder" action
  useEffect(() => {
    if (externalSourceDir && externalSourceDir !== sourceDir) {
      setThumbs({});
      setSummary(null);
      setProgress(null);
      setSourceDir(externalSourceDir);
    }
  }, [externalSourceDir]);

  // Listen to throttled `batch-progress` Tauri events
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    chromaApi
      .onBatchProgress((ev) => {
        setProgress(ev);
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => {
      unlisten?.();
    };
  }, []);

  // Rescan folder whenever sourceDir / filter / includeSubfolders changes
  useEffect(() => {
    if (!sourceDir) return;
    let cancelled = false;
    setScanning(true);
    chromaApi
      .scanBatchFolder(
        sourceDir,
        customOutputDir.trim() || null,
        filter,
        includeSubfolders
      )
      .then((res) => {
        if (cancelled) return;
        setScanResult(res);
      })
      .catch((err) => {
        if (!cancelled) {
          onStatusToast(String(err), true);
        }
      })
      .finally(() => {
        if (!cancelled) setScanning(false);
      });

    return () => {
      cancelled = true;
    };
  }, [sourceDir, customOutputDir, filter, includeSubfolders]);

  // Lazily extract fast thumbnails (using embedded JPEG for RAWs!) for first 20 filmstrip items
  useEffect(() => {
    if (!scanResult) return;
    let cancelled = false;
    const queue = scanResult.items
      .slice(0, 20)
      .filter((item) => !thumbs[item.path]);

    (async () => {
      for (const item of queue) {
        if (cancelled) break;
        try {
          const payload = await chromaApi.extractThumbnail(item.path, 180);
          if (!cancelled) {
            setThumbs((prev) => ({ ...prev, [item.path]: payload.dataUrl }));
          }
        } catch {
          // Corrupt thumbnail skipped gracefully
        }
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [scanResult]);

  const handlePickSource = async () => {
    const folder = await chromaApi.pickFolder("Select Source Photo / RAW Folder");
    if (folder) {
      setThumbs({});
      setSummary(null);
      setSourceDir(folder);
    }
  };

  const handlePickOutput = async () => {
    const folder = await chromaApi.pickFolder("Select Graded Output Folder");
    if (folder) {
      setCustomOutputDir(folder);
    }
  };

  const handleStartBatch = async () => {
    if (!sourceDir || !scanResult || scanResult.items.length === 0) {
      onStatusToast("Select a source folder containing supported photos or RAW files.", true);
      return;
    }

    if (
      strategyMode === "reference_match" &&
      !selectedLookId &&
      !activeReference
    ) {
      onStatusToast(
        "Load a Reference Still in the Reference tab or pick a Saved Look first.",
        true
      );
      return;
    }

    const effectiveLutId = batchLutId || customLuts[0]?.id || "";
    if (strategyMode === "custom_lut" && !effectiveLutId) {
      onStatusToast("Import or select a .cube 3D LUT first.", true);
      return;
    }

    setRunning(true);
    setSummary(null);
    setShowSkipped(false);
    setProgress({
      completed: 0,
      total: scanResult.items.length,
      currentFile: scanResult.items[0].fileName,
      fileType: scanResult.items[0].extension,
      elapsedMs: 0,
      failedCount: 0,
    });

    try {
      const result = await chromaApi.startBatchGrade({
        sourceDir,
        outputDir: customOutputDir.trim() || null,
        filter,
        includeSubfolders,
        strategy:
          strategyMode === "adaptive_per_image"
            ? {
                mode: "adaptive_per_image",
                style: batchAdaptiveStyle,
                skinProtection: adaptiveSkinProtection,
              }
            : strategyMode === "custom_lut"
            ? {
                mode: "custom_lut",
                lutId: effectiveLutId,
                skinProtection: adaptiveSkinProtection,
              }
            : {
                mode: "reference_match",
                colorMatch: refColorMatch,
                toneMatch: refToneMatch,
                skinProtection: refSkinProtection,
                savedLookId: selectedLookId || null,
              },
        fineTune,
        exportFormat,
        jpegQuality,
        overlay: overlayConfig,
      });
      setSummary(result);
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setRunning(false);
    }
  };

  const handleCancelBatch = async () => {
    await chromaApi.cancelBatchGrade();
  };

  const pct =
    progress && progress.total > 0
      ? Math.round((progress.completed / progress.total) * 100)
      : 0;

  return (
    <div className="p-2.5 space-y-2.5">
      {/* Source & Output Folder Selectors */}
      <div className="bg-[#232323] border border-[#323232] rounded p-2 space-y-1.5">
        <div className="flex items-center justify-between gap-1.5">
          <div className="min-w-0 flex-1">
            <div className="text-[10px] text-[#9c9c9c]">Source Folder</div>
            <div className="text-[11px] text-[#e5e5e5] truncate">
              {sourceDir || "No folder selected"}
            </div>
          </div>
          <button
            type="button"
            disabled={running}
            onClick={handlePickSource}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#2d2d2d] hover:bg-[#3a3a3a] border border-[#424242] text-[10.5px] text-[#e5e5e5] shrink-0 cursor-pointer"
          >
            <FolderOpen className="w-3 h-3" />
            <span>Source</span>
          </button>
        </div>

        <div className="flex items-center justify-between gap-1.5 pt-1 border-t border-[#2e2e2e]">
          <div className="min-w-0 flex-1">
            <div className="text-[10px] text-[#9c9c9c]">
              Output Folder (non-destructive)
            </div>
            <div className="text-[10.5px] text-[#bdbdbd] truncate">
              {customOutputDir ||
                scanResult?.resolvedOutputDir ||
                "<Source>/ChromaBridge_Graded"}
            </div>
          </div>
          <button
            type="button"
            disabled={running}
            onClick={handlePickOutput}
            className="px-2 py-1 rounded bg-[#292929] hover:bg-[#353535] border border-[#3c3c3c] text-[10.5px] text-[#cccccc] shrink-0 cursor-pointer"
          >
            Change
          </button>
        </div>

        {/* Filter pills + Include Subfolders */}
        <div className="flex items-center justify-between gap-1 pt-1">
          <div className="flex items-center rounded bg-[#181818] p-0.5 border border-[#2f2f2f]">
            {(
              [
                ["all", "All"],
                ["raw_only", "RAW Only"],
                ["standard_only", "JPEG/PNG"],
              ] as [FormatFilter, string][]
            ).map(([key, label]) => (
              <button
                key={key}
                type="button"
                disabled={running}
                onClick={() => setFilter(key)}
                className={`px-2 py-0.5 rounded text-[10px] transition-colors cursor-pointer ${
                  filter === key
                    ? "bg-[#2680eb] text-white font-medium"
                    : "text-[#a8a8a8] hover:text-[#e2e2e2]"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          <label className="flex items-center gap-1 text-[10.5px] text-[#c4c4c4] cursor-pointer">
            <input
              type="checkbox"
              disabled={running}
              checked={includeSubfolders}
              onChange={(e) => setIncludeSubfolders(e.target.checked)}
              className="accent-[#2680eb]"
            />
            <span>Subfolders</span>
          </label>
        </div>
      </div>

      {/* Filmstrip Spot-Check Bar */}
      {scanResult && (
        <div className="bg-[#1d1d1d] border border-[#303030] rounded p-2 space-y-1.5">
          <div className="flex items-center justify-between text-[10.5px]">
            <span className="text-[#dcdcdc] font-medium">
              {scanning
                ? "Scanning..."
                : `${scanResult.items.length} files (${scanResult.rawCount} RAW · ${scanResult.standardCount} Std)`}
            </span>
            <span className="text-[10px] text-[#969696]">
              Click thumb to spot-check
            </span>
          </div>

          {scanResult.items.length > 0 && (
            <div className="flex items-center gap-1.5 overflow-x-auto pb-1">
              {scanResult.items.slice(0, 30).map((item) => {
                const thumbUrl = thumbs[item.path];
                const selected = spotCheckedPath === item.path;
                return (
                  <button
                    key={item.path}
                    type="button"
                    onClick={() => {
                      setSpotCheckedPath(item.path);
                      onSpotCheckFile(item.path);
                    }}
                    title={`${item.relPath} — click to load into live Before/After WebGL2 preview`}
                    className={`relative shrink-0 w-14 h-12 rounded overflow-hidden border bg-[#141414] cursor-pointer ${
                      selected
                        ? "border-[#2680eb] ring-1 ring-[#2680eb]"
                        : "border-[#343434] hover:border-[#555555]"
                    }`}
                  >
                    {thumbUrl ? (
                      <img
                        src={thumbUrl}
                        alt={item.fileName}
                        className="w-full h-full object-cover block"
                      />
                    ) : (
                      <div className="w-full h-full flex items-center justify-center text-[9px] text-[#7e7e7e] px-1 truncate">
                        {item.extension}
                      </div>
                    )}
                    {item.isRaw && (
                      <span className="absolute top-0.5 right-0.5 px-1 rounded-xs bg-[#e68619] text-[#141414] text-[8.5px] font-bold leading-tight">
                        RAW
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      )}

      {/* Batch Strategy & Export Format */}
      <div className="bg-[#232323] border border-[#323232] rounded p-2 space-y-2">
        {customPresets.length > 0 && (
          <div className="flex items-center justify-between gap-2 pb-1.5 border-b border-[#2f2f2f]">
            <span className="text-[11px] text-[#dcdcdc] font-medium">
              My Preset
            </span>
            <select
              disabled={running}
              value={activePresetId ?? ""}
              onChange={(e) => {
                const found = customPresets.find(
                  (p) => p.id === e.target.value
                );
                if (!found) return;
                onApplyCustomPreset(found);
                if (found.grade.mode === "adaptive") {
                  setStrategyMode("adaptive_per_image");
                  setBatchAdaptiveStyle(found.grade.style);
                } else if (found.grade.mode === "custom_lut") {
                  setStrategyMode("custom_lut");
                  setBatchLutId(found.grade.lutId);
                } else {
                  setStrategyMode("reference_match");
                  setSelectedLookId(found.grade.savedLookId ?? "");
                }
              }}
              className="max-w-[195px] px-2 py-1 rounded bg-[#181818] border border-[#383838] text-[10.5px] text-[#ebebeb]"
            >
              <option value="">Apply Saved Preset...</option>
              {customPresets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </div>
        )}

        <div className="grid grid-cols-3 gap-1 bg-[#181818] p-0.5 rounded border border-[#2f2f2f]">
          <button
            type="button"
            disabled={running}
            onClick={() => setStrategyMode("adaptive_per_image")}
            className={`py-1 rounded text-[10px] cursor-pointer ${
              strategyMode === "adaptive_per_image"
                ? "bg-[#2e2e2e] text-white font-medium border border-[#454545]"
                : "text-[#a6a6a6]"
            }`}
          >
            Adaptive
          </button>
          <button
            type="button"
            disabled={running}
            onClick={() => setStrategyMode("reference_match")}
            className={`py-1 rounded text-[10px] cursor-pointer ${
              strategyMode === "reference_match"
                ? "bg-[#2e2e2e] text-white font-medium border border-[#454545]"
                : "text-[#a6a6a6]"
            }`}
          >
            Ref Match
          </button>
          <button
            type="button"
            disabled={running}
            onClick={() => setStrategyMode("custom_lut")}
            className={`py-1 rounded text-[10px] cursor-pointer ${
              strategyMode === "custom_lut"
                ? "bg-[#2e2e2e] text-white font-medium border border-[#454545]"
                : "text-[#a6a6a6]"
            }`}
          >
            .cube LUT
          </button>
        </div>

        {strategyMode === "adaptive_per_image" ? (
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] text-[#c8c8c8]">Adaptive Style</span>
            <select
              disabled={running}
              value={batchAdaptiveStyle}
              onChange={(e) =>
                setBatchAdaptiveStyle(e.target.value as AdaptiveStyle)
              }
              className="px-2 py-1 rounded bg-[#181818] border border-[#383838] text-[11px] text-[#e5e5e5]"
            >
              <option value="auto_balance">Auto Balance (Shot-by-Shot)</option>
              <option value="cinematic_complementary">
                Cinematic Complementary
              </option>
              <option value="film_emulation">Film Emulation</option>
              <option value="moody_editorial">Moody / Editorial</option>
            </select>
          </div>
        ) : strategyMode === "custom_lut" ? (
          <div className="flex items-center justify-between gap-1.5">
            <span className="text-[11px] text-[#c8c8c8]">3D LUT</span>
            <div className="flex items-center gap-1 min-w-0">
              <select
                disabled={running}
                value={batchLutId || customLuts[0]?.id || ""}
                onChange={(e) => setBatchLutId(e.target.value)}
                className="max-w-[148px] px-2 py-1 rounded bg-[#181818] border border-[#383838] text-[10.5px] text-[#e5e5e5]"
              >
                {customLuts.length === 0 ? (
                  <option value="">No .cube imported</option>
                ) : (
                  customLuts.map((l) => (
                    <option key={l.id} value={l.id}>
                      {l.name} ({l.originalSize}³)
                    </option>
                  ))
                )}
              </select>
              <button
                type="button"
                disabled={running}
                onClick={onImportCustomLut}
                className="px-2 py-1 rounded bg-[#2c2c2c] hover:bg-[#383838] border border-[#424242] text-[10px] text-[#e5e5e5] shrink-0 cursor-pointer"
              >
                Import
              </button>
            </div>
          </div>
        ) : (
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] text-[#c8c8c8]">Reference Source</span>
            <select
              disabled={running}
              value={selectedLookId}
              onChange={(e) => setSelectedLookId(e.target.value)}
              className="max-w-[190px] px-2 py-1 rounded bg-[#181818] border border-[#383838] text-[11px] text-[#e5e5e5]"
            >
              <option value="">
                {activeReference
                  ? `Active: ${activeReference.name}`
                  : "Active Reference Tab Still"}
              </option>
              {savedLooks.map((l) => (
                <option key={l.id} value={l.id}>
                  Saved: {l.name}
                </option>
              ))}
            </select>
          </div>
        )}

        {/* Export Format + JPEG Quality */}
        <div className="pt-1.5 border-t border-[#2f2f2f] space-y-1.5">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] text-[#c8c8c8]">Export Format</span>
            <select
              disabled={running}
              value={exportFormat}
              onChange={(e) =>
                setExportFormat(e.target.value as BatchExportFormat)
              }
              className="px-2 py-1 rounded bg-[#181818] border border-[#383838] text-[11px] text-[#e5e5e5]"
            >
              <option value="keep_original">
                Keep Original (RAW → JPG 95%)
              </option>
              <option value="jpeg">JPEG (Custom Quality)</option>
              <option value="png">Lossless PNG (8-bit)</option>
              <option value="tiff16">16-bit TIFF (Pro Photo/RAW)</option>
            </select>
          </div>

          {exportFormat === "jpeg" && (
            <div className="flex items-center justify-between gap-2">
              <span className="text-[10.5px] text-[#b5b5b5]">JPEG Quality</span>
              <div className="flex items-center gap-2 flex-1 max-w-[180px]">
                <input
                  type="range"
                  min={70}
                  max={100}
                  value={jpegQuality}
                  onChange={(e) => setJpegQuality(Number(e.target.value))}
                  className="cb-slider"
                />
                <span className="tabular-nums text-[10.5px] text-[#cccccc] w-8 text-right">
                  {jpegQuality}%
                </span>
              </div>
            </div>
          )}

          {/* Post-LUT Overlay & QR Status Link */}
          <div className="flex items-center justify-between gap-2 pt-1 border-t border-[#2d2d2d] text-[10.5px]">
            <span className="flex items-center gap-1 text-[#bdbdbd] truncate">
              <Frame className="w-3 h-3 text-[#6cb2ff] shrink-0" />
              <span>
                {overlayConfig.enableFrame ||
                overlayConfig.enableLogo ||
                overlayConfig.enableQr
                  ? "Frame / Logo / QR active for batch"
                  : "No Frame / QR overlay enabled"}
              </span>
            </span>
            <button
              type="button"
              onClick={onOpenOverlayDrawer}
              className="text-[10px] text-[#7cc0ff] hover:underline shrink-0 cursor-pointer"
            >
              Configure
            </button>
          </div>
        </div>
      </div>

      {/* Batch Execution Controls + Live Progress */}
      <div className="space-y-2">
        {!running ? (
          <button
            type="button"
            onClick={handleStartBatch}
            disabled={!scanResult || scanResult.items.length === 0}
            className="w-full flex items-center justify-center gap-1.5 py-1.5 rounded bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-45 text-white font-semibold text-[11.5px] cursor-pointer transition-colors"
          >
            <Play className="w-3.5 h-3.5" />
            <span>
              Start Parallel Batch Grade
              {scanResult ? ` (${scanResult.items.length} files)` : ""}
            </span>
          </button>
        ) : (
          <div className="bg-[#1e1e1e] border border-[#383838] rounded p-2 space-y-1.5">
            <div className="flex items-center justify-between text-[10.5px]">
              <span className="text-[#e5e5e5] font-medium truncate max-w-[205px]">
                {progress?.currentFile ?? "Processing..."}
              </span>
              <span className="tabular-nums text-[#6cb2ff]">
                {progress?.completed ?? 0}/{progress?.total ?? 0} ({pct}%)
              </span>
            </div>
            <div className="w-full h-2 rounded-full bg-[#121212] overflow-hidden border border-[#2e2e2e]">
              <div
                style={{ width: `${pct}%` }}
                className="h-full bg-[#2680eb] transition-all duration-150"
              />
            </div>
            <div className="flex items-center justify-between text-[10px] text-[#a5a5a5]">
              <span className="tabular-nums">
                {progress?.fileType ?? ""} ·{" "}
                {((progress?.elapsedMs ?? 0) / 1000).toFixed(1)}s
                {(progress?.failedCount ?? 0) > 0
                  ? ` · ${progress?.failedCount} skipped`
                  : ""}
              </span>
              <button
                type="button"
                onClick={handleCancelBatch}
                className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#e34850]/20 hover:bg-[#e34850]/35 border border-[#e34850] text-[#ff8b90] cursor-pointer"
              >
                <Square className="w-2.5 h-2.5" />
                <span>Cancel</span>
              </button>
            </div>
          </div>
        )}

        {/* Completion Summary */}
        {summary && (
          <div className="bg-[#1c2420] border border-[#2d523f] rounded p-2 space-y-1.5 text-[11px]">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 text-[#7ee2b8] font-medium">
                <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                <span>
                  {summary.cancelled ? "Batch Cancelled" : "Batch Complete"}:{" "}
                  {summary.succeeded}/{summary.total} graded in{" "}
                  {(summary.elapsedMs / 1000).toFixed(1)}s
                </span>
              </div>
              <button
                type="button"
                onClick={() =>
                  chromaApi.openFolderInExplorer(summary.outputDir)
                }
                className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#2a3831] hover:bg-[#364940] border border-[#3e5c4d] text-[10.5px] text-[#e2f5ec] shrink-0 cursor-pointer"
              >
                <ExternalLink className="w-3 h-3" />
                <span>Open Folder</span>
              </button>
            </div>

            {summary.skippedFiles.length > 0 && (
              <div className="pt-1 border-t border-[#2b4236]">
                <button
                  type="button"
                  onClick={() => setShowSkipped((s) => !s)}
                  className="flex items-center gap-1 text-[10.5px] text-[#f2be7e] cursor-pointer"
                >
                  <AlertCircle className="w-3 h-3 text-[#e68619]" />
                  <span>
                    {summary.skippedFiles.length} corrupt/unsupported file(s)
                    skipped — {showSkipped ? "hide" : "view details"}
                  </span>
                </button>
                {showSkipped && (
                  <ul className="mt-1 max-h-24 overflow-y-auto space-y-0.5 text-[10px] text-[#d6c2a8] bg-[#161616] p-1.5 rounded">
                    {summary.skippedFiles.map((sf, i) => (
                      <li key={i} className="truncate" title={sf.reason}>
                        <strong>{sf.path}:</strong> {sf.reason}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
