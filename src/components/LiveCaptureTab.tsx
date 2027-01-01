import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Aperture,
  Camera,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  FolderOpen,
  HardDrive,
  Info,
  LayoutGrid,
  Pause,
  Play,
  PowerOff,
  Printer,
  Radio,
  RefreshCw,
  Save,
  Sliders,
  Square,
  Timer,
  Usb,
  Video,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  AdaptiveStyle,
  CameraResolutionPreset,
  CustomLutMeta,
  CustomPreset,
  LiveCaptureStatus,
  LiveExportFormat,
  LiveFeedSelectionConfig,
  LiveFilmstripItem,
  LiveProcessingBehavior,
  OverlayConfig,
  PaperSizePreset,
  PhotoBoothCountdownSec,
  PhotoBoothLayoutKind,
  PrinterInfo,
  PrintFitMode,
  PrintJobConfig,
  ReferenceAnalysisPayload,
  SavedLookMeta,
  TetherCameraInfo,
  TetherSessionStatus,
} from "../types/chroma";

export interface VideoInputCamera {
  deviceId: string;
  label: string;
  isExternal: boolean;
}

type UnifiedCameraChoice =
  | {
      key: string;
      kind: "usb_ptp";
      ptp: TetherCameraInfo;
    }
  | {
      key: string;
      kind: "usb_uvc";
      uvc: VideoInputCamera;
    };

const BUILTIN_WEBCAM_HINTS = [
  "integrated",
  "facetime",
  "built-in",
  "internal",
  "front camera",
  "rear camera",
  "hp truevision",
  "lenovo easycamera",
  "acer hd user",
  "asus usb2.0 webcam",
];

function isExternalCameraLabel(label: string): boolean {
  const lower = label.toLowerCase();
  return !BUILTIN_WEBCAM_HINTS.some((kw) => lower.includes(kw));
}

interface LiveCaptureTabProps {
  // USB PTP Tether Session props
  tetherSession: TetherSessionStatus;
  busyConnectingTether: boolean;
  busyTriggeringShutter: boolean;
  lastTetherCameraId: string;
  onConnectTetherCamera: (cam: TetherCameraInfo) => void;
  onDisconnectTetherCamera: () => void;
  onTriggerTetherShutter: () => void;
  // UVC Direct Camera Feed props
  activeFeedSelection: LiveFeedSelectionConfig | null;
  inspectingStillWhileLive: boolean;
  lastCameraLabel: string;
  lastCameraResolution: CameraResolutionPreset;
  busyCapturingSnapshot: boolean;
  onConnectCameraFeed: (cfg: LiveFeedSelectionConfig) => void;
  onDisconnectCameraFeed: () => void;
  onReturnToLiveFeed: () => void;
  onTriggerCaptureFromSidebar: () => void;
  // Hot Folder Watcher props
  status: LiveCaptureStatus;
  detectingFileName: string | null;
  watchDir: string;
  outputDir: string;
  onChangeWatchDir: (dir: string) => void;
  onChangeOutputDir: (dir: string) => void;
  liveGradeMode: "adaptive" | "reference" | "custom_lut";
  onChangeLiveGradeMode: (m: "adaptive" | "reference" | "custom_lut") => void;
  adaptiveStyle: AdaptiveStyle;
  onChangeAdaptiveStyle: (s: AdaptiveStyle) => void;
  activeReference: ReferenceAnalysisPayload | null;
  savedLooks: SavedLookMeta[];
  onSelectSavedLook: (id: string) => void;
  customLuts: CustomLutMeta[];
  selectedCustomLutId: string | null;
  onSelectCustomLut: (id: string) => void;
  onImportCustomLut: () => void;
  customPresets: CustomPreset[];
  activePresetId: string | null;
  onApplyCustomPreset: (preset: CustomPreset) => void;
  overlayConfig: OverlayConfig;
  onChangeOverlayConfig: (next: OverlayConfig) => void;
  onOpenOverlayDrawer: () => void;
  behavior: LiveProcessingBehavior;
  onChangeBehavior: (b: LiveProcessingBehavior) => void;
  exportFormat: LiveExportFormat;
  onChangeExportFormat: (f: LiveExportFormat) => void;
  jpegQuality: number;
  onChangeJpegQuality: (q: number) => void;
  autoPrint: boolean;
  onChangeAutoPrint: (enabled: boolean) => void;
  autoPrintJob: PrintJobConfig;
  onChangeAutoPrintJob: (job: PrintJobConfig) => void;
  // Photo Booth Mode props
  boothModeEnabled: boolean;
  onChangeBoothModeEnabled: (enabled: boolean) => void;
  boothLayout: PhotoBoothLayoutKind;
  onChangeBoothLayout: (layout: PhotoBoothLayoutKind) => void;
  boothCountdownSec: PhotoBoothCountdownSec;
  onChangeBoothCountdownSec: (sec: PhotoBoothCountdownSec) => void;
  boothBgHex: string;
  onChangeBoothBgHex: (hex: string) => void;
  boothCutMarks: boolean;
  onChangeBoothCutMarks: (enabled: boolean) => void;
  boothSequenceActive: boolean;
  onStartBoothSequence: () => void;
  onAbortBoothSequence: () => void;
  selectedPendingShot: LiveFilmstripItem | null;
  busySavingShot: boolean;
  onStartWatching: () => void;
  onPauseResumeWatching: () => void;
  onStopWatching: () => void;
  onSavePendingShot: (item: LiveFilmstripItem) => void;
}

export const LiveCaptureTab: React.FC<LiveCaptureTabProps> = ({
  tetherSession,
  busyConnectingTether,
  busyTriggeringShutter,
  lastTetherCameraId,
  onConnectTetherCamera,
  onDisconnectTetherCamera,
  onTriggerTetherShutter,
  activeFeedSelection,
  inspectingStillWhileLive,
  lastCameraLabel,
  lastCameraResolution,
  busyCapturingSnapshot,
  onConnectCameraFeed,
  onDisconnectCameraFeed,
  onReturnToLiveFeed,
  onTriggerCaptureFromSidebar,
  status,
  detectingFileName,
  watchDir,
  outputDir,
  onChangeWatchDir,
  onChangeOutputDir,
  liveGradeMode,
  onChangeLiveGradeMode,
  adaptiveStyle,
  onChangeAdaptiveStyle,
  activeReference,
  savedLooks,
  onSelectSavedLook,
  customLuts,
  selectedCustomLutId,
  onSelectCustomLut,
  onImportCustomLut,
  customPresets,
  activePresetId,
  onApplyCustomPreset,
  overlayConfig,
  onChangeOverlayConfig,
  onOpenOverlayDrawer,
  behavior,
  onChangeBehavior,
  exportFormat,
  onChangeExportFormat,
  jpegQuality,
  onChangeJpegQuality,
  autoPrint,
  onChangeAutoPrint,
  autoPrintJob,
  onChangeAutoPrintJob,
  boothModeEnabled,
  onChangeBoothModeEnabled,
  boothLayout,
  onChangeBoothLayout,
  boothCountdownSec,
  onChangeBoothCountdownSec,
  boothBgHex,
  onChangeBoothBgHex,
  boothCutMarks,
  onChangeBoothCutMarks,
  boothSequenceActive,
  onStartBoothSequence,
  onAbortBoothSequence,
  selectedPendingShot,
  busySavingShot,
  onStartWatching,
  onPauseResumeWatching,
  onStopWatching,
  onSavePendingShot,
}) => {
  const [tetherCameras, setTetherCameras] = useState<TetherCameraInfo[]>([]);
  const [videoCameras, setVideoCameras] = useState<VideoInputCamera[]>([]);
  const [refreshingDevices, setRefreshingDevices] = useState<boolean>(false);
  const [deviceDetectError, setDeviceDetectError] = useState<string | null>(
    null
  );

  const [selectedChoiceKey, setSelectedChoiceKey] = useState<string>("");
  const [resolution, setResolution] = useState<CameraResolutionPreset>(
    lastCameraResolution || "auto"
  );

  const [hotFolderOpen, setHotFolderOpen] = useState<boolean>(() =>
    Boolean(status.running)
  );
  const [dcimCandidates, setDcimCandidates] = useState<string[]>([]);
  const [scanningDcim, setScanningDcim] = useState(false);
  const [printers, setPrinters] = useState<PrinterInfo[]>([]);
  const [setupError, setSetupError] = useState<string | null>(null);

  useEffect(() => {
    if (status.running) {
      setHotFolderOpen(true);
    }
  }, [status.running]);

  const scanAllCameras = useCallback(
    async (allowPermissionProbe = false, silentPoll = false) => {
      if (!silentPoll) {
        setRefreshingDevices(true);
        setDeviceDetectError(null);
      }
      try {
        // 1. Scan direct USB PTP / WPD / gphoto2 photo cameras from Rust
        const ptpListPromise = chromaApi.listTetherCameras().catch(() => []);

        // 2. Scan UVC / HDMI video capture streams from WebView MediaDevices
        let rawDevices = navigator.mediaDevices
          ? await navigator.mediaDevices.enumerateDevices()
          : [];
        let videoInputs = rawDevices.filter((d) => d.kind === "videoinput");

        if (
          allowPermissionProbe &&
          videoInputs.length > 0 &&
          videoInputs.every((d) => !d.label)
        ) {
          try {
            const probe = await navigator.mediaDevices.getUserMedia({
              video: true,
              audio: false,
            });
            probe.getTracks().forEach((t) => t.stop());
            rawDevices = await navigator.mediaDevices.enumerateDevices();
            videoInputs = rawDevices.filter((d) => d.kind === "videoinput");
          } catch {
            // Keep unlabelled fallback until user connects
          }
        }

        const mappedVideos: VideoInputCamera[] = videoInputs
          .map((d, idx) => {
            const label = d.label?.trim() || `Video Camera ${idx + 1}`;
            return {
              deviceId: d.deviceId,
              label,
              isExternal: isExternalCameraLabel(label),
            };
          })
          .sort((a, b) => Number(b.isExternal) - Number(a.isExternal));

        const ptpList = await ptpListPromise;
        setTetherCameras(ptpList);
        setVideoCameras(mappedVideos);

        const choices: UnifiedCameraChoice[] = [
          ...ptpList.map((ptp) => ({
            key: `ptp::${ptp.id}`,
            kind: "usb_ptp" as const,
            ptp,
          })),
          ...mappedVideos.map((uvc) => ({
            key: `uvc::${uvc.deviceId}`,
            kind: "usb_uvc" as const,
            uvc,
          })),
        ];

        setSelectedChoiceKey((prev) => {
          if (prev && choices.some((c) => c.key === prev)) {
            return prev;
          }
          // Prefer remembered USB PTP camera -> any Ready USB PTP camera -> remembered UVC -> external UVC -> first
          const byTetherId = lastTetherCameraId
            ? choices.find(
                (c) => c.kind === "usb_ptp" && c.ptp.id === lastTetherCameraId
              )
            : undefined;
          const firstReadyPtp = choices.find(
            (c) =>
              c.kind === "usb_ptp" &&
              c.ptp.transport !== "mass_storage_warning"
          );
          const bySavedUvc = lastCameraLabel
            ? choices.find(
                (c) =>
                  c.kind === "usb_uvc" &&
                  c.uvc.label.toLowerCase() === lastCameraLabel.toLowerCase()
              )
            : undefined;
          const externalUvc = choices.find(
            (c) => c.kind === "usb_uvc" && c.uvc.isExternal
          );
          const chosen =
            byTetherId ??
            firstReadyPtp ??
            bySavedUvc ??
            externalUvc ??
            choices[0];
          return chosen?.key ?? "";
        });
      } catch (err) {
        if (!silentPoll) {
          setDeviceDetectError(
            err instanceof Error ? err.message : String(err)
          );
        }
      } finally {
        if (!silentPoll) {
          setRefreshingDevices(false);
        }
      }
    },
    [lastTetherCameraId, lastCameraLabel]
  );

  // Initial scan + 2-second USB hot-plug polling while no live camera session is connected
  useEffect(() => {
    void scanAllCameras(true, false);

    const mediaDevices = navigator.mediaDevices;
    const onDeviceChange = () => {
      void scanAllCameras(false, true);
    };
    mediaDevices?.addEventListener("devicechange", onDeviceChange);

    const isAnyConnected =
      tetherSession.connected || Boolean(activeFeedSelection);
    const pollTimer = !isAnyConnected
      ? window.setInterval(() => {
          void scanAllCameras(false, true);
        }, 2000)
      : null;

    return () => {
      mediaDevices?.removeEventListener("devicechange", onDeviceChange);
      if (pollTimer !== null) {
        window.clearInterval(pollTimer);
      }
    };
  }, [
    tetherSession.connected,
    activeFeedSelection,
    scanAllCameras,
  ]);

  useEffect(() => {
    if (!autoPrint) return;
    chromaApi
      .listPrinters()
      .then((list) => {
        setPrinters(list);
        if (!autoPrintJob.printerName && list.length > 0) {
          const def = list.find((p) => p.isDefault) ?? list[0];
          onChangeAutoPrintJob({ ...autoPrintJob, printerName: def.name });
        }
      })
      .catch(() => {});
  }, [autoPrint]);

  const unifiedChoices: UnifiedCameraChoice[] = useMemo(
    () => [
      ...tetherCameras.map((ptp) => ({
        key: `ptp::${ptp.id}`,
        kind: "usb_ptp" as const,
        ptp,
      })),
      ...videoCameras.map((uvc) => ({
        key: `uvc::${uvc.deviceId}`,
        kind: "usb_uvc" as const,
        uvc,
      })),
    ],
    [tetherCameras, videoCameras]
  );

  const selectedChoice = useMemo(
    () => unifiedChoices.find((c) => c.key === selectedChoiceKey) ?? null,
    [unifiedChoices, selectedChoiceKey]
  );

  const handleConnectSelectedCamera = () => {
    if (!outputDir.trim()) {
      setSetupError(
        "Step 1 required: Choose a Save / Output Folder first before connecting your camera."
      );
      return;
    }
    if (autoPrint && !autoPrintJob.printerName.trim()) {
      setSetupError(
        "Select a target Printer for Auto-Print (or turn Auto-Print off)."
      );
      return;
    }
    if (!selectedChoice) {
      setSetupError("Plug in a USB camera and select it from the list.");
      return;
    }

    setSetupError(null);
    if (selectedChoice.kind === "usb_ptp") {
      if (activeFeedSelection) {
        onDisconnectCameraFeed();
      }
      onConnectTetherCamera(selectedChoice.ptp);
    } else {
      if (tetherSession.connected) {
        onDisconnectTetherCamera();
      }
      onConnectCameraFeed({
        deviceId: selectedChoice.uvc.deviceId,
        deviceLabel: selectedChoice.uvc.label,
        resolution,
      });
    }
  };

  const handleScanDcim = async () => {
    setScanningDcim(true);
    try {
      const dirs = await chromaApi.detectDcimFolders();
      setDcimCandidates(dirs);
      if (dirs.length === 1) {
        onChangeWatchDir(dirs[0]);
      }
    } finally {
      setScanningDcim(false);
    }
  };

  const handleValidateAndStartWatcher = () => {
    if (!outputDir.trim()) {
      setSetupError(
        "Step 1 required: Choose a Save / Output Folder for graded photos first."
      );
      return;
    }
    if (!watchDir.trim()) {
      setSetupError(
        "Choose your Camera Tethered Hot Folder or DCIM directory first."
      );
      return;
    }
    if (outputDir.trim().toLowerCase() === watchDir.trim().toLowerCase()) {
      setSetupError(
        "Save Folder and Camera Watch Folder must be different folders."
      );
      return;
    }
    if (autoPrint && !autoPrintJob.printerName.trim()) {
      setSetupError(
        "Select a target Printer for Auto-Print (or turn Auto-Print off)."
      );
      return;
    }
    setSetupError(null);
    onStartWatching();
  };

  const isSelectedAlreadyConnected = Boolean(
    selectedChoice &&
      ((selectedChoice.kind === "usb_ptp" &&
        tetherSession.connected &&
        tetherSession.cameraId === selectedChoice.ptp.id) ||
        (selectedChoice.kind === "usb_uvc" &&
          activeFeedSelection?.deviceId === selectedChoice.uvc.deviceId))
  );

  const isSelectedMassStorageBlocked =
    selectedChoice?.kind === "usb_ptp" &&
    selectedChoice.ptp.status.state === "mass_storage_mode";

  return (
    <div className="p-2.5 space-y-2.5">
      {/* Return to Live View banner when inspecting a Filmstrip shot while USB Tether or UVC Feed is active */}
      {(tetherSession.connected || activeFeedSelection) &&
        inspectingStillWhileLive && (
          <div className="bg-[#1b2838] border border-[#2c578a] rounded p-2 flex items-center justify-between gap-2">
            <span className="text-[10.5px] text-[#c7e0ff] truncate">
              Inspecting captured still
            </span>
            <button
              type="button"
              onClick={onReturnToLiveFeed}
              className="flex items-center gap-1 px-2 py-1 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white text-[10.5px] font-semibold shrink-0 cursor-pointer"
            >
              <Video className="w-3 h-3" />
              <span>Back to Live View</span>
            </button>
          </div>
        )}

      {/* One-Click Save bar when Preview First mode has an unsaved shot selected */}
      {selectedPendingShot && selectedPendingShot.status !== "saved" && (
        <div className="bg-[#1c2838] border border-[#2f5a8c] rounded p-2 flex items-center justify-between gap-2">
          <div className="min-w-0">
            <div className="text-[11px] font-semibold text-[#d4e8ff] truncate tabular-nums">
              Ready to Save #
              {String(selectedPendingShot.shotIndex).padStart(3, "0")} ·{" "}
              {selectedPendingShot.fileName}
            </div>
            <div className="text-[10px] text-[#94b8e0]">
              {outputDir
                ? "Adjust sliders if needed, then save to Output Folder"
                : "Select a Save / Output Folder below first"}
            </div>
          </div>
          <button
            type="button"
            disabled={busySavingShot}
            onClick={() => onSavePendingShot(selectedPendingShot)}
            className="flex items-center gap-1 px-2.5 py-1.5 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white font-semibold text-[11px] shrink-0 cursor-pointer"
          >
            <Save className="w-3.5 h-3.5" />
            <span>
              {busySavingShot
                ? "Saving..."
                : autoPrint
                ? "Save & Print"
                : "Save Shot"}
            </span>
          </button>
        </div>
      )}

      {/* Active USB PTP Tether Session Card */}
      {tetherSession.connected && (
        <div className="bg-[#172820] border border-[#2c5942] rounded p-2 space-y-1.5">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 min-w-0">
              <span className="w-2.5 h-2.5 rounded-full bg-[#2d9d78] animate-pulse shrink-0" />
              <span className="text-[11.5px] font-semibold text-[#b8f5d8] truncate">
                {tetherSession.cameraModel ?? "USB Camera"} Tethered
              </span>
            </div>
            <span className="px-1.5 py-0.5 rounded bg-[#121c17] border border-[#274a38] text-[10.5px] text-[#7ee2b8] tabular-nums shrink-0">
              {tetherSession.shotsCaptured} shot
              {tetherSession.shotsCaptured === 1 ? "" : "s"}
            </span>
          </div>

          {detectingFileName && (
            <div className="flex items-center gap-1.5 text-[10.5px] text-[#80c2ff]">
              <Radio className="w-3 h-3 animate-spin shrink-0" />
              <span className="truncate">
                Transferring {detectingFileName} over USB...
              </span>
            </div>
          )}

          <div className="grid grid-cols-[1fr_auto_auto] gap-1.5 pt-0.5">
            <button
              type="button"
              disabled={busyTriggeringShutter}
              onClick={onTriggerTetherShutter}
              className="flex items-center justify-center gap-1.5 py-1.5 px-2.5 rounded bg-[#e34850] hover:bg-[#f2555d] disabled:opacity-50 text-white font-semibold text-[11px] cursor-pointer"
            >
              <Aperture className="w-3.5 h-3.5" />
              <span>
                {busyTriggeringShutter ? "Shooting..." : "Capture Now"}
              </span>
            </button>
            <button
              type="button"
              onClick={onDisconnectTetherCamera}
              title="Disconnect USB camera & unlock camera controls"
              className="flex items-center gap-1 px-2 py-1.5 rounded bg-[#3b2022] hover:bg-[#4f282b] border border-[#6e3338] text-[10.5px] text-[#ffadb2] cursor-pointer"
            >
              <PowerOff className="w-3 h-3" />
              <span>Disconnect</span>
            </button>
            {outputDir && (
              <button
                type="button"
                onClick={() => chromaApi.openFolderInExplorer(outputDir)}
                title="Open Graded Output Folder"
                className="px-2 py-1.5 rounded bg-[#263830] hover:bg-[#31473d] border border-[#3c5c4d] text-[#e2f5ec] cursor-pointer"
              >
                <ExternalLink className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
        </div>
      )}

      {/* ================= STEP 1: SELECT SAVE / OUTPUT FOLDER FIRST ================= */}
      <div
        className={`rounded p-2 space-y-1.5 border ${
          !outputDir.trim()
            ? "bg-[#252018] border-[#664a22]"
            : "bg-[#232323] border-[#323232]"
        }`}
      >
        <div className="flex items-center justify-between">
          <span className="text-[11px] font-semibold text-[#e6e6e6] flex items-center gap-1.5">
            <FolderOpen className="w-3.5 h-3.5 text-[#6cb2ff]" />
            <span>
              1. Select Save / Output Folder{" "}
              <span className="text-[#e68619]">*</span>
            </span>
          </span>
          {outputDir && (
            <button
              type="button"
              onClick={() => chromaApi.openFolderInExplorer(outputDir)}
              title="Open Output Folder in Explorer / Finder"
              className="flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#2c2c2c] hover:bg-[#383838] border border-[#3e3e3e] text-[10px] text-[#cfcfcf] cursor-pointer"
            >
              <ExternalLink className="w-2.5 h-2.5" />
              <span>Open</span>
            </button>
          )}
        </div>

        <div className="bg-[#181818] border border-[#2f2f2f] rounded-lg p-1.5 flex items-center justify-between gap-1.5">
          <div className="min-w-0 flex-1">
            <div
              title={
                outputDir ||
                "Required first — choose folder where graded shots save"
              }
              className={`text-[10.5px] truncate ${
                outputDir ? "text-[#e8e8e8]" : "text-[#d4a96a] italic"
              }`}
            >
              {outputDir ||
                "Required first — choose folder where graded shots save"}
            </div>
          </div>
          <button
            type="button"
            disabled={status.running}
            onClick={async () => {
              const dir = await chromaApi.pickFolder(
                "Select Save / Output Folder for Graded Camera Shots"
              );
              if (dir) {
                onChangeOutputDir(dir);
                setSetupError(null);
              }
            }}
            className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-45 text-white font-semibold text-[10.5px] shrink-0 cursor-pointer"
          >
            <FolderOpen className="w-3 h-3" />
            <span>{outputDir ? "Change" : "Choose Folder"}</span>
          </button>
        </div>
      </div>

      {/* ================= STEP 2: USB CAMERA DETECTION & LIVE VIEW ================= */}
      <div className="bg-[#232323] border border-[#323232] rounded p-2 space-y-2">
        <div className="flex items-center justify-between">
          <span className="text-[11px] font-semibold text-[#e6e6e6] flex items-center gap-1.5">
            <Usb className="w-3.5 h-3.5 text-[#6cb2ff]" />
            <span>2. Detect & Connect USB Camera</span>
          </span>
          <button
            type="button"
            disabled={refreshingDevices}
            onClick={() => scanAllCameras(true, false)}
            className="flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#2c2c2c] hover:bg-[#383838] border border-[#3e3e3e] text-[10px] text-[#cfcfcf] cursor-pointer"
          >
            <RefreshCw
              className={`w-2.5 h-2.5 ${
                refreshingDevices ? "animate-spin" : ""
              }`}
            />
            <span>Refresh</span>
          </button>
        </div>

        {deviceDetectError && (
          <div className="px-2 py-1 rounded bg-[#361c1e] border border-[#6b2d31] text-[10px] text-[#ffb8bc]">
            {deviceDetectError}
          </div>
        )}

        {unifiedChoices.length > 0 ? (
          <div className="space-y-1.5">
            {unifiedChoices.map((choice) => {
              const isSelected = choice.key === selectedChoiceKey;

              if (choice.kind === "usb_ptp") {
                const cam = choice.ptp;
                const isThisConnected =
                  tetherSession.connected && tetherSession.cameraId === cam.id;
                const st = cam.status;

                return (
                  <button
                    key={choice.key}
                    type="button"
                    onClick={() => {
                      setSelectedChoiceKey(choice.key);
                      setSetupError(null);
                    }}
                    className={`w-full text-left p-1.5 rounded border transition-colors cursor-pointer space-y-1 ${
                      isSelected
                        ? "bg-[#2680eb]/18 border-[#2680eb] text-white"
                        : "bg-[#191919] hover:bg-[#212121] border-[#303030] text-[#dcdcdc]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-1.5">
                      <div className="text-[11px] font-semibold truncate flex items-center gap-1.5">
                        {isThisConnected ? (
                          <span className="w-2 h-2 rounded-full bg-[#2d9d78] animate-pulse shrink-0" />
                        ) : (
                          <Camera className="w-3.5 h-3.5 text-[#7cc0ff] shrink-0" />
                        )}
                        <span className="truncate">{cam.model}</span>
                      </div>
                      <span className="px-1.5 py-0.2 rounded-xs bg-[#1b3149] border border-[#2f5680] text-[9px] text-[#9acaff] font-medium shrink-0">
                        {cam.connectionLabel}
                      </span>
                    </div>

                    <div className="flex flex-wrap items-center gap-1">
                      {st.state === "ready" && (
                        <span className="px-1.5 py-0.2 rounded-xs bg-[#193b2d] border border-[#2b664d] text-[9px] text-[#7ee2b8] font-medium">
                          {isThisConnected ? "Connected · Live" : "Ready"}
                        </span>
                      )}
                      {st.state === "busy" && (
                        <span className="px-1.5 py-0.2 rounded-xs bg-[#3d2123] border border-[#70363a] text-[9px] text-[#ffadb2] font-medium">
                          {st.hint}
                        </span>
                      )}
                      {st.state === "mass_storage_mode" && (
                        <span className="px-1.5 py-0.2 rounded-xs bg-[#3d2c15] border border-[#6b4c23] text-[9px] text-[#f5be7d] font-medium">
                          Mass Storage Mode
                        </span>
                      )}
                      {cam.supportsLiveView && (
                        <span className="px-1 py-0.2 rounded-xs bg-[#242424] border border-[#3a3a3a] text-[8.5px] text-[#bcbcbc]">
                          EVF Live View + Auto-Import
                        </span>
                      )}
                    </div>

                    {st.state === "mass_storage_mode" && (
                      <p className="text-[9.5px] text-[#d9be98] leading-snug flex items-start gap-1 pt-0.5">
                        <Info className="w-3 h-3 text-[#e68619] shrink-0 mt-0.5" />
                        <span>{st.hint}</span>
                      </p>
                    )}
                  </button>
                );
              }

              // USB UVC / HDMI Video Stream Camera Card
              const uvc = choice.uvc;
              const isThisStreaming =
                activeFeedSelection?.deviceId === uvc.deviceId;
              return (
                <button
                  key={choice.key}
                  type="button"
                  onClick={() => {
                    setSelectedChoiceKey(choice.key);
                    setSetupError(null);
                  }}
                  className={`w-full text-left p-1.5 rounded border transition-colors cursor-pointer space-y-1 ${
                    isSelected
                      ? "bg-[#2680eb]/18 border-[#2680eb] text-white"
                      : "bg-[#191919] hover:bg-[#212121] border-[#303030] text-[#dcdcdc]"
                  }`}
                >
                  <div className="flex items-center justify-between gap-1.5">
                    <div className="text-[11px] font-medium truncate flex items-center gap-1.5">
                      {isThisStreaming ? (
                        <span className="w-2 h-2 rounded-full bg-[#e34850] animate-pulse shrink-0" />
                      ) : (
                        <Video className="w-3.5 h-3.5 text-[#8bc2ff] shrink-0" />
                      )}
                      <span className="truncate">{uvc.label}</span>
                    </div>
                    <span className="px-1.5 py-0.2 rounded-xs bg-[#222834] border border-[#3a4559] text-[9px] text-[#b8cdf0] shrink-0">
                      USB UVC Video
                    </span>
                  </div>
                  <div className="flex items-center gap-1">
                    <span className="px-1.5 py-0.2 rounded-xs bg-[#193b2d] border border-[#2b664d] text-[9px] text-[#7ee2b8] font-medium">
                      {isThisStreaming ? "Streaming" : "Ready"}
                    </span>
                    {uvc.isExternal && (
                      <span className="px-1 py-0.2 rounded-xs bg-[#1e324a] border border-[#2f527a] text-[8.5px] text-[#8bc2ff]">
                        External
                      </span>
                    )}
                  </div>
                </button>
              );
            })}
          </div>
        ) : (
          <div className="px-3 py-3 rounded-lg bg-[#17171a] border border-dashed border-[#32323a] text-[10.5px] text-[#b0b0b8] space-y-2 text-center">
            <div className="font-medium text-[#dcdce4]">
              {refreshingDevices
                ? "Scanning USB ports for cameras..."
                : "No USB or video camera detected yet"}
            </div>
            <div className="text-[9.5px] text-[#8d8d96] leading-relaxed">
              Plug your Sony (PC Remote mode), Canon EOS, Nikon, or UVC camera
              into USB — ChromaBridge auto-detects it within 2 seconds.
            </div>
            <div>
              <button
                type="button"
                disabled={refreshingDevices}
                onClick={() => scanAllCameras(true, false)}
                className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-[#252830] hover:bg-[#313642] border border-[#3d4352] text-[#d6e4ff] text-[10px] font-semibold cursor-pointer"
              >
                <RefreshCw
                  className={`w-3 h-3 ${
                    refreshingDevices ? "animate-spin" : ""
                  }`}
                />
                <span>Scan for Cameras</span>
              </button>
            </div>
          </div>
        )}

        {/* Resolution picker shown only when a UVC video stream camera is selected */}
        {selectedChoice?.kind === "usb_uvc" && (
          <div className="flex items-center justify-between gap-2 pt-1 border-t border-[#2f2f2f]">
            <span className="text-[10.5px] text-[#c8c8c8]">UVC Resolution</span>
            <select
              value={resolution}
              onChange={(e) => {
                const nextRes = e.target.value as CameraResolutionPreset;
                setResolution(nextRes);
                if (
                  activeFeedSelection &&
                  activeFeedSelection.deviceId === selectedChoice.uvc.deviceId
                ) {
                  onConnectCameraFeed({
                    deviceId: selectedChoice.uvc.deviceId,
                    deviceLabel: selectedChoice.uvc.label,
                    resolution: nextRes,
                  });
                }
              }}
              className="px-2 py-1 rounded bg-[#171717] border border-[#363636] text-[10.5px] text-[#e5e5e5]"
            >
              <option value="auto">Auto (Highest Available)</option>
              <option value="1080p">1920×1080 (1080p)</option>
              <option value="720p">1280×720 (720p)</option>
            </select>
          </div>
        )}

        {setupError && (
          <div className="px-2 py-1.5 rounded bg-[#361c1e] border border-[#6b2d31] text-[10.5px] text-[#ffb8bc] flex items-start gap-1.5">
            <AlertTriangle className="w-3.5 h-3.5 text-[#ff8b90] shrink-0 mt-0.5" />
            <span>{setupError}</span>
          </div>
        )}

        {/* Primary Connect / Retry / UVC Snapshot Controls */}
        {!isSelectedAlreadyConnected ? (
          <button
            type="button"
            disabled={
              !selectedChoice ||
              busyConnectingTether ||
              isSelectedMassStorageBlocked
            }
            onClick={handleConnectSelectedCamera}
            className="w-full flex items-center justify-center gap-1.5 py-1.5 rounded bg-[#2d9d78] hover:bg-[#36b389] disabled:opacity-45 text-white font-semibold text-[11.5px] cursor-pointer transition-colors"
          >
            {busyConnectingTether ? (
              <>
                <RefreshCw className="w-3.5 h-3.5 animate-spin" />
                <span>Connecting USB Camera...</span>
              </>
            ) : selectedChoice?.kind === "usb_ptp" &&
              selectedChoice.ptp.status.state === "busy" ? (
              <>
                <RefreshCw className="w-3.5 h-3.5" />
                <span>Retry Connect & Start Live View</span>
              </>
            ) : (
              <>
                <Camera className="w-3.5 h-3.5" />
                <span>
                  {tetherSession.connected || activeFeedSelection
                    ? "Switch Camera & Start Live View"
                    : "Connect & Start Live View"}
                </span>
              </>
            )}
          </button>
        ) : (
          selectedChoice?.kind === "usb_uvc" &&
          activeFeedSelection && (
            <div className="grid grid-cols-[1fr_auto] gap-1.5 pt-0.5">
              <button
                type="button"
                disabled={busyCapturingSnapshot}
                onClick={onTriggerCaptureFromSidebar}
                className="flex items-center justify-center gap-1.5 py-1.5 px-3 rounded bg-[#e34850] hover:bg-[#f2555d] disabled:opacity-50 text-white font-semibold text-[11px] cursor-pointer"
              >
                <Aperture className="w-3.5 h-3.5" />
                <span>
                  {busyCapturingSnapshot
                    ? "Capturing..."
                    : "Capture Snapshot"}
                </span>
              </button>
              <button
                type="button"
                onClick={onDisconnectCameraFeed}
                className="flex items-center gap-1 px-2.5 py-1.5 rounded bg-[#2f2223] hover:bg-[#452b2e] border border-[#5e3438] text-[10.5px] text-[#ffadb2] cursor-pointer"
              >
                <PowerOff className="w-3.5 h-3.5" />
                <span>Disconnect</span>
              </button>
            </div>
          )
        )}
      </div>

      {/* ================= STEP 3: LIVE GRADING, OVERLAY & SAVE SETTINGS ================= */}
      <div className="bg-[#232323] border border-[#323232] rounded p-2 space-y-2">
        <div className="text-[11px] font-semibold text-[#e6e6e6]">
          3. Live Grade, Overlay & Auto-Save
        </div>

        {customPresets.length > 0 && (
          <div className="flex items-center justify-between gap-2 pb-1 border-b border-[#2e2e2e]">
            <span className="text-[10.5px] text-[#dcdcdc] font-medium">
              My Preset
            </span>
            <select
              value={activePresetId ?? ""}
              onChange={(e) => {
                const found = customPresets.find(
                  (p) => p.id === e.target.value
                );
                if (found) onApplyCustomPreset(found);
              }}
              className="max-w-[195px] px-2 py-1 rounded bg-[#171717] border border-[#363636] text-[10.5px] text-[#e5e5e5]"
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

        <div className="grid grid-cols-3 gap-1 bg-[#171717] p-0.5 rounded border border-[#2f2f2f]">
          <button
            type="button"
            onClick={() => onChangeLiveGradeMode("adaptive")}
            className={`py-1 rounded text-[10px] cursor-pointer ${
              liveGradeMode === "adaptive"
                ? "bg-[#2e2e2e] text-white font-medium"
                : "text-[#a4a4a4]"
            }`}
          >
            Adaptive
          </button>
          <button
            type="button"
            onClick={() => onChangeLiveGradeMode("reference")}
            className={`py-1 rounded text-[10px] cursor-pointer ${
              liveGradeMode === "reference"
                ? "bg-[#2e2e2e] text-white font-medium"
                : "text-[#a4a4a4]"
            }`}
          >
            Ref Match
          </button>
          <button
            type="button"
            onClick={() => onChangeLiveGradeMode("custom_lut")}
            className={`py-1 rounded text-[10px] cursor-pointer ${
              liveGradeMode === "custom_lut"
                ? "bg-[#2e2e2e] text-white font-medium"
                : "text-[#a4a4a4]"
            }`}
          >
            .cube LUT
          </button>
        </div>

        {liveGradeMode === "adaptive" ? (
          <div className="flex items-center justify-between gap-2">
            <span className="text-[10.5px] text-[#c8c8c8]">Style</span>
            <select
              value={adaptiveStyle}
              onChange={(e) =>
                onChangeAdaptiveStyle(e.target.value as AdaptiveStyle)
              }
              className="px-2 py-1 rounded bg-[#171717] border border-[#363636] text-[10.5px] text-[#e5e5e5]"
            >
              <option value="auto_balance">Auto Balance</option>
              <option value="cinematic_complementary">
                Cinematic Complementary
              </option>
              <option value="film_emulation">Film Emulation</option>
              <option value="moody_editorial">Moody / Editorial</option>
            </select>
          </div>
        ) : liveGradeMode === "custom_lut" ? (
          <div className="flex items-center justify-between gap-1.5">
            <span className="text-[10.5px] text-[#c8c8c8]">3D LUT</span>
            <div className="flex items-center gap-1 min-w-0">
              <select
                value={selectedCustomLutId ?? customLuts[0]?.id ?? ""}
                onChange={(e) => {
                  if (e.target.value) onSelectCustomLut(e.target.value);
                }}
                className="max-w-[150px] px-2 py-1 rounded bg-[#171717] border border-[#363636] text-[10.5px] text-[#e5e5e5]"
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
                onClick={onImportCustomLut}
                className="px-2 py-1 rounded bg-[#2c2c2c] hover:bg-[#383838] border border-[#424242] text-[10px] text-[#e5e5e5] shrink-0 cursor-pointer"
              >
                Import
              </button>
            </div>
          </div>
        ) : (
          <div className="flex items-center justify-between gap-2">
            <span className="text-[10.5px] text-[#c8c8c8]">Reference</span>
            <select
              value=""
              onChange={(e) => {
                if (e.target.value) onSelectSavedLook(e.target.value);
              }}
              className="max-w-[200px] px-2 py-1 rounded bg-[#171717] border border-[#363636] text-[10.5px] text-[#e5e5e5]"
            >
              <option value="">
                {activeReference
                  ? `Active: ${activeReference.name}`
                  : "Select Saved Look or Reference Tab"}
              </option>
              {savedLooks.map((l) => (
                <option key={l.id} value={l.id}>
                  Load: {l.name}
                </option>
              ))}
            </select>
          </div>
        )}

        {/* Quick Overlay Toggles */}
        <div className="flex items-center justify-between gap-1.5 pt-1 border-t border-[#2e2e2e]">
          <div className="flex items-center gap-2.5 text-[10.5px] text-[#d0d0d0]">
            <label className="flex items-center gap-1 cursor-pointer">
              <input
                type="checkbox"
                checked={overlayConfig.enableFrame}
                onChange={(e) =>
                  onChangeOverlayConfig({
                    ...overlayConfig,
                    enableFrame: e.target.checked,
                  })
                }
                className="accent-[#2680eb]"
              />
              <span>Frame</span>
            </label>
            <label className="flex items-center gap-1 cursor-pointer">
              <input
                type="checkbox"
                checked={overlayConfig.enableLogo}
                onChange={(e) =>
                  onChangeOverlayConfig({
                    ...overlayConfig,
                    enableLogo: e.target.checked,
                  })
                }
                className="accent-[#2680eb]"
              />
              <span>Logo</span>
            </label>
            <label className="flex items-center gap-1 cursor-pointer">
              <input
                type="checkbox"
                checked={overlayConfig.enableQr}
                onChange={(e) =>
                  onChangeOverlayConfig({
                    ...overlayConfig,
                    enableQr: e.target.checked,
                  })
                }
                className="accent-[#2680eb]"
              />
              <span>QR</span>
            </label>
          </div>
          <button
            type="button"
            onClick={onOpenOverlayDrawer}
            className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#2b2b2b] hover:bg-[#373737] border border-[#3f3f3f] text-[10px] text-[#cfcfcf] cursor-pointer"
          >
            <Sliders className="w-2.5 h-2.5" />
            <span>Configure</span>
          </button>
        </div>

        {/* Processing Behavior & Format */}
        <div className="pt-1 border-t border-[#2e2e2e] space-y-1.5">
          <div className="grid grid-cols-2 gap-1 bg-[#171717] p-0.5 rounded border border-[#2f2f2f]">
            <button
              type="button"
              onClick={() => onChangeBehavior("auto_grade_and_save")}
              className={`py-1 rounded text-[10px] cursor-pointer ${
                behavior === "auto_grade_and_save"
                  ? "bg-[#2680eb] text-white font-medium"
                  : "text-[#a4a4a4]"
              }`}
            >
              Auto-Grade & Auto-Save
            </button>
            <button
              type="button"
              onClick={() => onChangeBehavior("preview_first")}
              className={`py-1 rounded text-[10px] cursor-pointer ${
                behavior === "preview_first"
                  ? "bg-[#2680eb] text-white font-medium"
                  : "text-[#a4a4a4]"
              }`}
            >
              Preview First
            </button>
          </div>

          <div className="flex items-center justify-between gap-2">
            <span className="text-[10.5px] text-[#c8c8c8]">Export Format</span>
            <select
              value={exportFormat}
              onChange={(e) =>
                onChangeExportFormat(e.target.value as LiveExportFormat)
              }
              className="px-2 py-1 rounded bg-[#171717] border border-[#363636] text-[10.5px] text-[#e5e5e5]"
            >
              <option value="jpeg">JPEG ({jpegQuality}% Quality)</option>
              <option value="png">Lossless PNG</option>
            </select>
          </div>

          {exportFormat === "jpeg" && (
            <div className="grid grid-cols-[70px_1fr_36px] items-center gap-1.5 text-[10px]">
              <span className="text-[#b0b0b0]">Quality</span>
              <input
                type="range"
                min={70}
                max={100}
                value={jpegQuality}
                onChange={(e) => onChangeJpegQuality(Number(e.target.value))}
                className="cb-slider"
              />
              <span className="tabular-nums text-right text-[#cccccc]">
                {jpegQuality}%
              </span>
            </div>
          )}

          {/* Optional Auto-Print */}
          <div className="pt-1 border-t border-[#2e2e2e] space-y-1.5">
            <label className="flex items-center justify-between cursor-pointer">
              <span className="flex items-center gap-1.5 text-[10.5px] text-[#d6d6d6]">
                <Printer className="w-3 h-3 text-[#6cb2ff]" />
                <span>Auto-Print after saving</span>
              </span>
              <input
                type="checkbox"
                checked={autoPrint}
                onChange={(e) => onChangeAutoPrint(e.target.checked)}
                className="accent-[#2680eb]"
              />
            </label>

            {autoPrint && (
              <div className="grid grid-cols-2 gap-1.5 pt-0.5">
                <select
                  value={autoPrintJob.printerName}
                  onChange={(e) =>
                    onChangeAutoPrintJob({
                      ...autoPrintJob,
                      printerName: e.target.value,
                    })
                  }
                  className="col-span-2 px-2 py-1 rounded bg-[#161616] border border-[#363636] text-[10px] text-[#e5e5e5]"
                >
                  <option value="">Select Printer...</option>
                  {printers.map((p) => (
                    <option key={p.name} value={p.name}>
                      {p.name}
                      {p.isDefault ? " (Default)" : ""}
                    </option>
                  ))}
                </select>
                <select
                  value={autoPrintJob.paperSize}
                  onChange={(e) =>
                    onChangeAutoPrintJob({
                      ...autoPrintJob,
                      paperSize: e.target.value as PaperSizePreset,
                    })
                  }
                  className="px-1.5 py-1 rounded bg-[#161616] border border-[#363636] text-[10px] text-[#dcdcdc]"
                >
                  <option value="4x6">4×6 in</option>
                  <option value="5x7">5×7 in</option>
                  <option value="6x8">6×8 in</option>
                  <option value="a4">A4</option>
                  <option value="letter">Letter</option>
                  <option value="printer_default">Default Size</option>
                </select>
                <select
                  value={autoPrintJob.fitMode}
                  onChange={(e) =>
                    onChangeAutoPrintJob({
                      ...autoPrintJob,
                      fitMode: e.target.value as PrintFitMode,
                    })
                  }
                  className="px-1.5 py-1 rounded bg-[#161616] border border-[#363636] text-[10px] text-[#dcdcdc]"
                >
                  <option value="fill_borderless">Fill / Borderless</option>
                  <option value="fit">Fit Whole Image</option>
                </select>
                {autoPrintJob.printerName.trim() && (
                  <button
                    type="button"
                    onClick={() => {
                      chromaApi
                        .openPrinterDriverProperties(autoPrintJob.printerName)
                        .catch(() => {});
                    }}
                    className="col-span-2 flex items-center justify-center gap-1 py-1 px-2 rounded bg-[#1b2736] hover:bg-[#243447] border border-[#2f4c6e] text-[#b8dbff] text-[10px] font-medium cursor-pointer"
                  >
                    <ExternalLink className="w-2.5 h-2.5 shrink-0" />
                    <span>Printer Driver Properties (Enable Borderless)</span>
                  </button>
                )}
              </div>
            )}
          </div>
        </div>
      </div>

      {/* ================= 4. MULTI-SHOT PHOTO BOOTH LAYOUTS ================= */}
      <div className="bg-[#222222] border border-[#353535] rounded p-2.5 space-y-2">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <LayoutGrid className="w-3.5 h-3.5 text-[#75b8ff]" />
            <span className="text-[11px] font-semibold text-[#ebebeb]">
              Photo Booth Mode (4×6 · 300 DPI)
            </span>
          </div>
          <label className="flex items-center gap-1.5 cursor-pointer">
            <input
              type="checkbox"
              checked={boothModeEnabled}
              disabled={boothSequenceActive}
              onChange={(e) => onChangeBoothModeEnabled(e.target.checked)}
              className="accent-[#2680eb]"
            />
            <span className="text-[10.5px] font-medium text-[#d6d6d6]">
              {boothModeEnabled ? "Enabled" : "Off"}
            </span>
          </label>
        </div>

        {boothModeEnabled && (
          <div className="space-y-2 pt-1 border-t border-[#2f2f2f] text-[10.5px]">
            <div className="grid grid-cols-2 gap-1">
              {(
                [
                  ["single_shot", "Single Shot (4×6)", "1 pose"],
                  ["two_up", "2-Up (4×6)", "2 poses"],
                  ["four_up_grid", "4-Up Grid (4×6)", "4 poses"],
                  ["double_strip_3", "Double Strip 3-Pose", "2×6×2 · 3 poses"],
                  ["double_strip", "Double Strip 4-Pose", "2×6×2 · 4 poses"],
                ] as const
              ).map(([kind, title, sub]) => {
                const selected = boothLayout === kind;
                return (
                  <button
                    key={kind}
                    type="button"
                    disabled={boothSequenceActive}
                    onClick={() => onChangeBoothLayout(kind)}
                    className={`px-2 py-1.5 rounded border text-left transition-colors cursor-pointer ${
                      selected
                        ? "bg-[#2680eb]/22 border-[#3f91f5] text-white"
                        : "bg-[#171717] hover:bg-[#202020] border-[#323232] text-[#cfcfcf]"
                    }`}
                  >
                    <div className="font-semibold text-[10.5px] leading-tight">
                      {title}
                    </div>
                    <div className="text-[9.5px] text-[#a6a6a6] mt-0.5">
                      {sub}
                    </div>
                  </button>
                );
              })}
            </div>

            {/* Countdown Timer & Sheet Background */}
            <div className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-1 text-[#c8c8c8]">
                <Timer className="w-3 h-3 text-[#75b8ff]" />
                <span>Countdown</span>
              </span>
              <div className="flex items-center gap-1 bg-[#161616] p-0.5 rounded border border-[#323232]">
                {([3, 5, 0] as const).map((sec) => (
                  <button
                    key={sec}
                    type="button"
                    disabled={boothSequenceActive}
                    onClick={() => onChangeBoothCountdownSec(sec)}
                    className={`px-2.5 py-0.5 rounded text-[10px] font-medium tabular-nums cursor-pointer ${
                      boothCountdownSec === sec
                        ? "bg-[#2680eb] text-white"
                        : "text-[#b0b0b0] hover:text-white"
                    }`}
                  >
                    {sec === 0 ? "Manual" : `${sec}s`}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex items-center justify-between gap-2">
              <span className="text-[#c8c8c8]">Sheet Border</span>
              <div className="flex items-center gap-1 bg-[#161616] p-0.5 rounded border border-[#323232]">
                {(
                  [
                    ["#FFFFFF", "Pure White"],
                    ["#121212", "Matte Black"],
                  ] as const
                ).map(([hex, lbl]) => (
                  <button
                    key={hex}
                    type="button"
                    disabled={boothSequenceActive}
                    onClick={() => onChangeBoothBgHex(hex)}
                    className={`px-2 py-0.5 rounded text-[10px] font-medium cursor-pointer ${
                      boothBgHex.toUpperCase() === hex
                        ? "bg-[#2f2f2f] text-white"
                        : "text-[#a8a8a8] hover:text-white"
                    }`}
                  >
                    {lbl}
                  </button>
                ))}
              </div>
            </div>

            {(boothLayout === "double_strip" ||
              boothLayout === "double_strip_3") && (
              <label className="flex items-center gap-1.5 text-[10px] text-[#cfcfcf] cursor-pointer">
                <input
                  type="checkbox"
                  checked={boothCutMarks}
                  disabled={boothSequenceActive}
                  onChange={(e) => onChangeBoothCutMarks(e.target.checked)}
                  className="accent-[#2680eb]"
                />
                <span>Include subtle center scissor cut ticks (2×6 × 2)</span>
              </label>
            )}

            {boothSequenceActive ? (
              <button
                type="button"
                onClick={onAbortBoothSequence}
                className="w-full flex items-center justify-center gap-1.5 py-2 px-3 rounded bg-[#a82a33] hover:bg-[#c2343e] text-white font-semibold text-[11px] cursor-pointer"
              >
                <Square className="w-3.5 h-3.5" />
                <span>Cancel Active Booth Sequence</span>
              </button>
            ) : (
              <button
                type="button"
                disabled={
                  !tetherSession.connected &&
                  !activeFeedSelection &&
                  !status.running
                }
                onClick={onStartBoothSequence}
                title="Run automatic countdown, capture all layout poses, grade per slot, composite Frame/QR, and save/print 300-DPI 4×6 sheet"
                className="w-full flex items-center justify-center gap-1.5 py-2 px-3 rounded bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-45 text-white font-semibold text-[11.5px] cursor-pointer transition-colors"
              >
                <Aperture className="w-3.5 h-3.5" />
                <span>
                  Start Photo Booth (
                  {boothLayout === "single_shot"
                    ? "1 Pose"
                    : boothLayout === "two_up"
                    ? "2 Poses"
                    : boothLayout === "double_strip_3"
                    ? "3 Poses"
                    : "4 Poses"}
                  )
                </span>
              </button>
            )}
          </div>
        )}
      </div>

      {/* ================= COLLAPSIBLE HOT FOLDER FALLBACK ================= */}
      <div className="bg-[#1e1e1e] border border-[#303030] rounded overflow-hidden">
        <button
          type="button"
          onClick={() => setHotFolderOpen((o) => !o)}
          className="w-full px-2 py-1.5 flex items-center justify-between text-left hover:bg-[#252525] cursor-pointer"
        >
          <span className="flex items-center gap-1.5 text-[10.5px] font-medium text-[#c8c8c8]">
            {hotFolderOpen ? (
              <ChevronDown className="w-3.5 h-3.5 text-[#9a9a9a]" />
            ) : (
              <ChevronRight className="w-3.5 h-3.5 text-[#9a9a9a]" />
            )}
            <Radio className="w-3 h-3 text-[#6cb2ff]" />
            <span>Or watch a Hot Folder (Wi-Fi / FTP / SD DCIM)</span>
          </span>
          {status.running && (
            <span className="px-1.5 py-0.2 rounded-xs bg-[#193b2d] border border-[#2b664d] text-[9px] text-[#7ee2b8] font-medium">
              Watching
            </span>
          )}
        </button>

        {hotFolderOpen && (
          <div className="p-2 border-t border-[#2c2c2c] space-y-2">
            {status.running && (
              <div className="bg-[#192821] border border-[#2c5942] rounded p-2 space-y-1.5">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span
                      className={`w-2 h-2 rounded-full shrink-0 ${
                        status.paused
                          ? "bg-[#e68619]"
                          : "bg-[#2d9d78] animate-pulse"
                      }`}
                    />
                    <span className="text-[11px] font-semibold text-[#b8f5d8] truncate">
                      {status.paused
                        ? "Hot Folder Paused"
                        : "Watching Hot Folder"}
                    </span>
                  </div>
                  <span className="text-[10px] text-[#7ee2b8] tabular-nums shrink-0">
                    {status.shotsCaptured} shot
                    {status.shotsCaptured === 1 ? "" : "s"}
                  </span>
                </div>

                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={onPauseResumeWatching}
                    className="flex-1 flex items-center justify-center gap-1 py-1 rounded bg-[#263830] hover:bg-[#31473d] border border-[#3c5c4d] text-[10.5px] text-[#e2f5ec] cursor-pointer"
                  >
                    {status.paused ? (
                      <>
                        <Play className="w-3 h-3" />
                        <span>Resume</span>
                      </>
                    ) : (
                      <>
                        <Pause className="w-3 h-3" />
                        <span>Pause</span>
                      </>
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={onStopWatching}
                    className="flex-1 flex items-center justify-center gap-1 py-1 rounded bg-[#3b2022] hover:bg-[#4f282b] border border-[#6e3338] text-[10.5px] text-[#ffadb2] cursor-pointer"
                  >
                    <Square className="w-3 h-3" />
                    <span>Stop</span>
                  </button>
                </div>
              </div>
            )}

            <div className="bg-[#171717] border border-[#2d2d2d] rounded p-1.5 space-y-1.5">
              <div className="flex items-center justify-between gap-1.5">
                <div className="min-w-0 flex-1">
                  <div className="text-[10px] text-[#9e9e9e]">
                    Hot Folder / SD DCIM Source
                  </div>
                  <div
                    className={`text-[10.5px] truncate ${
                      watchDir ? "text-[#e5e5e5]" : "text-[#7c7c7c] italic"
                    }`}
                  >
                    {watchDir || "Select folder where external app drops shots"}
                  </div>
                </div>
                <div className="flex items-center gap-1 shrink-0">
                  <button
                    type="button"
                    disabled={status.running || scanningDcim}
                    onClick={handleScanDcim}
                    title="Auto-detect mounted SD card DCIM directories"
                    className="flex items-center gap-1 px-1.5 py-1 rounded bg-[#262626] hover:bg-[#333333] disabled:opacity-45 border border-[#3a3a3a] text-[10px] text-[#c8c8c8] cursor-pointer"
                  >
                    <HardDrive className="w-3 h-3 text-[#6cb2ff]" />
                    <span>DCIM</span>
                  </button>
                  <button
                    type="button"
                    disabled={status.running}
                    onClick={async () => {
                      const dir = await chromaApi.pickFolder(
                        "Select Camera Hot Folder"
                      );
                      if (dir) {
                        onChangeWatchDir(dir);
                        setSetupError(null);
                      }
                    }}
                    className="flex items-center gap-1 px-2 py-1 rounded bg-[#2c2c2c] hover:bg-[#383838] disabled:opacity-45 border border-[#404040] text-[10.5px] text-[#e5e5e5] cursor-pointer"
                  >
                    <FolderOpen className="w-3 h-3" />
                    <span>Select</span>
                  </button>
                </div>
              </div>

              {dcimCandidates.length > 0 && !status.running && (
                <div className="flex flex-wrap gap-1 pt-0.5">
                  {dcimCandidates.map((d) => (
                    <button
                      key={d}
                      type="button"
                      onClick={() => {
                        onChangeWatchDir(d);
                        setSetupError(null);
                      }}
                      className="px-1.5 py-0.5 rounded bg-[#202c3b] hover:bg-[#293a4f] border border-[#355375] text-[9.5px] text-[#a6d0ff] truncate max-w-full cursor-pointer"
                    >
                      Use {d}
                    </button>
                  ))}
                </div>
              )}
            </div>

            {!status.running && (
              <button
                type="button"
                onClick={handleValidateAndStartWatcher}
                className="w-full flex items-center justify-center gap-1.5 py-1.5 rounded bg-[#2b3b4e] hover:bg-[#344961] border border-[#3f5978] text-[#d9ecff] font-medium text-[11px] cursor-pointer transition-colors"
              >
                <Radio className="w-3.5 h-3.5" />
                <span>Start Hot Folder Watcher</span>
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
