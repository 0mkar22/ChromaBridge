import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  ImageDown,
  Printer,
  RefreshCw,
  X,
} from "lucide-react";
import { chromaApi } from "./lib/tauriClient";
import {
  computeCenteredPresetCropBox,
  defaultCropForImage,
  isIdentityCrop,
  passesCullFilter,
} from "./lib/cullingHelpers";
import { TopToolbar } from "./components/TopToolbar";
import { LutPreviewCanvas } from "./components/LutPreviewCanvas";
import { CameraFeedView } from "./components/CameraFeedView";
import { TetherLiveView } from "./components/TetherLiveView";
import { DiagnosticsStrip } from "./components/DiagnosticsStrip";
import { AdaptiveTab } from "./components/AdaptiveTab";
import { ReferenceTab } from "./components/ReferenceTab";
import { BatchTab } from "./components/BatchTab";
import { LiveCaptureTab } from "./components/LiveCaptureTab";
import { OverlayPanel } from "./components/OverlayPanel";
import { FineTunePanel } from "./components/FineTunePanel";
import { PrintModal } from "./components/PrintModal";
import { PrintPreviewModal } from "./components/PrintPreviewModal";
import { PrintQueueDrawer } from "./components/PrintQueueDrawer";
import { GuestDeliveryDrawer } from "./components/GuestDeliveryDrawer";
import { EventQrCardModal } from "./components/EventQrCardModal";
import { PhotoBoothOverlayHud } from "./components/PhotoBoothOverlayHud";
import { SettingsModal } from "./components/SettingsModal";
import { EventSessionModal } from "./components/EventSessionModal";
import { ShortcutsModal } from "./components/ShortcutsModal";
import {
  DEFAULT_FINE_TUNE,
  DEFAULT_OVERLAY_CONFIG,
  type AdaptiveProposal,
  type AdaptiveStyle,
  type AiVisionRefinement,
  type AppSettings,
  type BatchFileItem,
  type CameraResolutionPreset,
  type CreateEventSessionRequest,
  type CropStraightenParams,
  type CullFilterMode,
  type CustomLutMeta,
  type CustomPreset,
  type EventGradePreset,
  type EventSession,
  type FineTuneParams,
  type GDriveUploadJob,
  type GradeSpec,
  type GuestDeliveryStatusPayload,
  type LiveCaptureDynamicSettings,
  type LiveCaptureStatus,
  type LiveExportFormat,
  type LiveFeedSelectionConfig,
  type LiveFilmstripItem,
  type LiveProcessingBehavior,
  type LiveSceneAnalysisPayload,
  type LoadedImagePayload,
  type OverlayConfig,
  type OverlayPresetMeta,
  type OverlayVisualAssets,
  type PaperSizePreset,
  type PhotoBoothCountdownSec,
  type PhotoBoothLayoutKind,
  type PhotoCullState,
  type PreviewLutPayload,
  type PrintExecutionReport,
  type PrintJobConfig,
  type PrintPreviewPayload,
  type PrintQueueSnapshot,
  type ReferenceAnalysisPayload,
  type SavedLookMeta,
  type SessionSnapshotRecord,
  type TetherCameraInfo,
  type TetherSessionStatus,
  type WorkspaceTab,
} from "./types/chroma";

function generateCalibrationChartDataUrl(): string {
  const canvas = document.createElement("canvas");
  canvas.width = 720;
  canvas.height = 460;
  const ctx = canvas.getContext("2d")!;

  const sky = ctx.createLinearGradient(0, 0, 720, 320);
  sky.addColorStop(0, "#1c3b5e");
  sky.addColorStop(0.55, "#4a6378");
  sky.addColorStop(1, "#c98557");
  ctx.fillStyle = sky;
  ctx.fillRect(0, 0, 720, 340);

  const skins = [
    "#f4d5c3",
    "#e7b89c",
    "#d29973",
    "#b07451",
    "#7e4c32",
    "#4d2d1e",
  ];
  skins.forEach((hex, idx) => {
    ctx.fillStyle = hex;
    ctx.beginPath();
    ctx.roundRect(36 + idx * 110, 56, 94, 138, 12);
    ctx.fill();
  });

  const cinemaSwatches = [
    "#c93b2b",
    "#e08a1e",
    "#d8c53b",
    "#3d8c52",
    "#237a8c",
    "#2c55a8",
    "#734199",
    "#b54a78",
  ];
  cinemaSwatches.forEach((hex, idx) => {
    ctx.fillStyle = hex;
    ctx.fillRect(36 + idx * 82, 224, 72, 74);
  });

  const gray = ctx.createLinearGradient(36, 0, 684, 0);
  gray.addColorStop(0, "#050505");
  gray.addColorStop(0.5, "#777777");
  gray.addColorStop(1, "#fafafa");
  ctx.fillStyle = gray;
  ctx.fillRect(36, 332, 648, 88);

  return canvas.toDataURL("image/jpeg", 0.94);
}

function blobToBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onloadend = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsDataURL(blob);
  });
}

function folderBaseName(dirPath: string): string {
  const parts = dirPath.replace(/[\\/]+$/, "").split(/[\\/]/);
  return parts[parts.length - 1] || dirPath;
}

function statusDriveFallbackUrl(
  st: GuestDeliveryStatusPayload | null
): string | null {
  return st?.activeEventDriveFolderUrl ?? null;
}

function serializeSnapshotsForSession(
  items: LiveFilmstripItem[]
): SessionSnapshotRecord[] {
  return items.slice(0, 60).map((it) => ({
    shotIndex: it.shotIndex,
    sourcePath: it.sourcePath,
    fileName: it.fileName,
    isRaw: it.isRaw,
    thumbDataUrl: it.thumbDataUrl,
    status: it.status,
    savedPath: it.savedPath,
    cleanPath: it.cleanPath,
    printed: it.printed,
  }));
}

function restoreFilmstripFromSession(
  records?: SessionSnapshotRecord[]
): LiveFilmstripItem[] {
  if (!records || records.length === 0) return [];
  return records.map((rec) => ({
    shotIndex: rec.shotIndex,
    sourcePath: rec.sourcePath,
    fileName: rec.fileName,
    isRaw: rec.isRaw,
    thumbDataUrl: rec.thumbDataUrl,
    imagePayload: null,
    status:
      rec.status === "saved"
        ? "saved"
        : rec.status === "saving"
        ? "saving"
        : "pending",
    savedPath: rec.savedPath,
    cleanPath: rec.cleanPath,
    printed: rec.printed,
  }));
}

export const App: React.FC = () => {
  const [activeTab, setActiveTab] = useState<WorkspaceTab>("edit");
  const [filmstripCollapsed, setFilmstripCollapsed] = useState<boolean>(false);
  const [showShortcutsModal, setShowShortcutsModal] = useState<boolean>(false);
  const [keyHoldBefore, setKeyHoldBefore] = useState<boolean>(false);
  const [zoomCommand, setZoomCommand] = useState<{
    seq: number;
    action: "in" | "out" | "reset";
  } | null>(null);

  // Event Session Workspace & Filmstrip Culling state
  const [eventSessions, setEventSessions] = useState<EventSession[]>([]);
  const [activeEventSession, setActiveEventSession] =
    useState<EventSession | null>(null);
  const [showNewEventModal, setShowNewEventModal] = useState<boolean>(false);
  const [photoCullMap, setPhotoCullMap] = useState<
    Record<string, PhotoCullState>
  >({});
  const [cullFilter, setCullFilter] = useState<CullFilterMode>("all");
  const restoringSessionRef = useRef<boolean>(false);

  // Phase 11: Production Print Queue & Multi-Shot Photo Booth state
  const [printQueueOpen, setPrintQueueOpen] = useState<boolean>(false);
  const [printQueueSnapshot, setPrintQueueSnapshot] =
    useState<PrintQueueSnapshot>({
      jobs: [],
      poolConfig: { enabledPrinters: [], loadBalanceEnabled: false },
      printerProfiles: [],
      counts: { queued: 0, printing: 0, completed: 0, failed: 0 },
    });

  const [boothModeEnabled, setBoothModeEnabled] = useState<boolean>(false);
  const [boothLayout, setBoothLayout] =
    useState<PhotoBoothLayoutKind>("two_up");
  const [boothCountdownSec, setBoothCountdownSec] =
    useState<PhotoBoothCountdownSec>(3);
  const [boothBgHex, setBoothBgHex] = useState<string>("#FFFFFF");
  const [boothCutMarks, setBoothCutMarks] = useState<boolean>(true);
  const [boothSequenceActive, setBoothSequenceActive] =
    useState<boolean>(false);
  const [boothSecondsLeft, setBoothSecondsLeft] = useState<number | null>(null);
  const [boothFlashActive, setBoothFlashActive] = useState<boolean>(false);
  const [boothAssembling, setBoothAssembling] = useState<boolean>(false);
  const [boothCapturedPoses, setBoothCapturedPoses] = useState<
    Array<{ sourcePath: string; thumbDataUrl: string }>
  >([]);
  const boothSequenceActiveRef = useRef<boolean>(false);
  boothSequenceActiveRef.current = boothSequenceActive;
  const boothCapturedPosesRef = useRef<
    Array<{ sourcePath: string; thumbDataUrl: string }>
  >([]);
  boothCapturedPosesRef.current = boothCapturedPoses;

  // Phase 12 & 13: Guest Delivery (Google Drive v3, Offline Wi-Fi, Event QR Card & Live Wall)
  const [guestDeliveryOpen, setGuestDeliveryOpen] = useState<boolean>(false);
  const [showEventQrCardModal, setShowEventQrCardModal] =
    useState<boolean>(false);
  const [deliveryStatus, setDeliveryStatus] =
    useState<GuestDeliveryStatusPayload | null>(null);
  const [liveWallOpen, setLiveWallOpen] = useState<boolean>(false);
  const activeEventSessionRef = useRef<EventSession | null>(null);
  activeEventSessionRef.current = activeEventSession;

  // Per-photo non-destructive Crop & Straighten state
  const [cropByPhotoKey, setCropByPhotoKey] = useState<
    Record<string, CropStraightenParams>
  >({});

  // Opened Folder Filmstrip state (via Top Bar "Open Folder")
  const [openedFolderDir, setOpenedFolderDir] = useState<string | null>(null);
  const [folderItems, setFolderItems] = useState<BatchFileItem[]>([]);
  const [folderThumbs, setFolderThumbs] = useState<Record<string, string>>({});

  const [loadedImage, setLoadedImage] = useState<LoadedImagePayload | null>(
    null
  );
  const [localSourcePath, setLocalSourcePath] = useState<string | null>(null);
  const [proposals, setProposals] = useState<AdaptiveProposal[]>([]);
  const [aiRefinement, setAiRefinement] = useState<AiVisionRefinement | null>(
    null
  );

  // Edit (Adaptive Grade / Imported .cube LUT / My Presets) state
  const [editGradeMode, setEditGradeMode] = useState<
    "adaptive" | "custom_lut"
  >("adaptive");
  const [adaptiveStyle, setAdaptiveStyle] =
    useState<AdaptiveStyle>("auto_balance");
  const [adaptiveSkinProt, setAdaptiveSkinProt] = useState<number>(70);
  const [customLuts, setCustomLuts] = useState<CustomLutMeta[]>([]);
  const [selectedCustomLutId, setSelectedCustomLutId] = useState<
    string | null
  >(null);
  const [customPresets, setCustomPresets] = useState<CustomPreset[]>([]);
  const [activeCustomPresetId, setActiveCustomPresetId] = useState<
    string | null
  >(null);

  // Reference Match state
  const [reference, setReference] = useState<ReferenceAnalysisPayload | null>(
    null
  );
  const [savedLooks, setSavedLooks] = useState<SavedLookMeta[]>([]);
  const [activeSavedLookId, setActiveSavedLookId] = useState<string | null>(
    null
  );
  const [refColorMatch, setRefColorMatch] = useState<number>(85);
  const [refToneMatch, setRefToneMatch] = useState<number>(55);
  const [refSkinProt, setRefSkinProt] = useState<number>(75);

  // Shared preview LUT & real-time WebGL2 fine-tune sliders (including Skin Smoothing & Sharpness)
  const [previewLut, setPreviewLut] = useState<PreviewLutPayload | null>(null);
  const [fineTune, setFineTune] = useState<FineTuneParams>(DEFAULT_FINE_TUNE);

  // Custom PNG Frame, Logo & Dynamic QR Overlay State
  const [overlayOpen, setOverlayOpen] = useState<boolean>(false);
  const [overlayConfig, setOverlayConfig] = useState<OverlayConfig>(
    DEFAULT_OVERLAY_CONFIG
  );
  const [activeOverlayPresetId, setActiveOverlayPresetId] = useState<
    string | null
  >(null);
  const [overlayAssets, setOverlayAssets] = useState<OverlayVisualAssets>({
    landscapeFrame: null,
    portraitFrame: null,
    logo: null,
    qrPreview: null,
  });
  const [overlayPresets, setOverlayPresets] = useState<OverlayPresetMeta[]>([]);

  // Direct USB PTP Tethering, UVC Camera Feed & Hot-Folder Auto-Import State
  const [tetherSession, setTetherSession] = useState<TetherSessionStatus>({
    connected: false,
    cameraId: null,
    cameraModel: null,
    vendor: null,
    outputDir: null,
    liveViewStreaming: false,
    supportsLiveView: false,
    shotsCaptured: 0,
  });
  const [busyConnectingTether, setBusyConnectingTether] =
    useState<boolean>(false);
  const [busyTriggeringShutter, setBusyTriggeringShutter] =
    useState<boolean>(false);

  const [activeFeedSelection, setActiveFeedSelection] =
    useState<LiveFeedSelectionConfig | null>(null);
  const [inspectingStillWhileLive, setInspectingStillWhileLive] =
    useState<boolean>(false);
  const [snapshotCounter, setSnapshotCounter] = useState<number>(0);
  const [busyCapturingSnapshot, setBusyCapturingSnapshot] =
    useState<boolean>(false);

  const [liveStatus, setLiveStatus] = useState<LiveCaptureStatus>({
    running: false,
    paused: false,
    watchDir: null,
    outputDir: null,
    shotsCaptured: 0,
  });
  const [liveWatchDir, setLiveWatchDir] = useState<string>("");
  const [liveOutputDir, setLiveOutputDir] = useState<string>("");
  const [liveGradeMode, setLiveGradeMode] = useState<
    "adaptive" | "reference" | "custom_lut"
  >("adaptive");
  const [liveBehavior, setLiveBehavior] =
    useState<LiveProcessingBehavior>("auto_grade_and_save");
  const [liveExportFormat, setLiveExportFormat] =
    useState<LiveExportFormat>("jpeg");
  const [liveJpegQuality, setLiveJpegQuality] = useState<number>(95);
  const [liveAutoPrint, setLiveAutoPrint] = useState<boolean>(false);
  const [liveAutoPrintJob, setLiveAutoPrintJob] = useState<PrintJobConfig>({
    printerName: "",
    paperSize: "4x6",
    fitMode: "fill_borderless",
    orientation: "auto",
    copies: 1,
    mediaType: "auto_photo",
  });
  const liveAutoPrintJobRef = useRef<PrintJobConfig>(liveAutoPrintJob);
  liveAutoPrintJobRef.current = liveAutoPrintJob;

  const [liveAutoRotate, setLiveAutoRotate] = useState<boolean>(true);
  const [liveManualRotationDeg, setLiveManualRotationDeg] = useState<number>(0);
  const [liveAutoLighting, setLiveAutoLighting] = useState<boolean>(true);
  const [liveGradeLocked, setLiveGradeLocked] = useState<boolean>(false);
  const [liveSceneAnalysis, setLiveSceneAnalysis] =
    useState<LiveSceneAnalysisPayload | null>(null);
  const [busyQuickPrinting, setBusyQuickPrinting] = useState<boolean>(false);
  const pendingTetherPrintJobRef = useRef<PrintJobConfig | null>(null);
  const [detectingFileName, setDetectingFileName] = useState<string | null>(
    null
  );
  const [liveFilmstrip, setLiveFilmstrip] = useState<LiveFilmstripItem[]>([]);
  const [activeLiveShotIndex, setActiveLiveShotIndex] = useState<number | null>(
    null
  );
  const [busySavingLiveShot, setBusySavingLiveShot] = useState<boolean>(false);

  // Direct Print Modal & In-App Print Preview Modal Target
  const [printModalTarget, setPrintModalTarget] = useState<{
    open: boolean;
    label: string;
    alreadyRenderedPath: string | null;
    sourcePath: string | null;
    shotIndex: number;
  }>({
    open: false,
    label: "",
    alreadyRenderedPath: null,
    sourcePath: null,
    shotIndex: 1,
  });
  const [inAppPrintPreview, setInAppPrintPreview] = useState<{
    payload: PrintPreviewPayload;
    printJob: PrintJobConfig;
    cacheNonce: number;
    appDisplayDataUrl: string | null;
  } | null>(null);

  // Workstation settings & transient UI states
  const [settings, setSettings] = useState<AppSettings>({
    geminiApiKey: "",
    rawConcurrency: 2,
    lastLiveWatchDir: "",
    lastLiveOutputDir: "",
    lastPrinterName: "",
    lastPaperSize: "4x6",
    lastCameraLabel: "",
    lastCameraResolution: "auto",
    lastTetherCameraId: "",
    lastEventSessionId: null,
  });
  const [showSettings, setShowSettings] = useState(false);
  const [busyApplying, setBusyApplying] = useState(false);
  const [busyAi, setBusyAi] = useState(false);
  const [isDragHovering, setIsDragHovering] = useState(false);
  const [toasts, setToasts] = useState<
    Array<{ id: number; text: string; isError: boolean }>
  >([]);
  const toastSeqRef = useRef<number>(0);

  const dismissToast = useCallback((id: number) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const showToast = useCallback((text: string, isError = false) => {
    const id = ++toastSeqRef.current;
    setToasts((prev) => [...prev.slice(-2), { id, text, isError }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 4600);
  }, []);

  const activePhotoKey =
    localSourcePath ?? loadedImage?.sourcePath ?? loadedImage?.sourceLabel ?? "";

  const activeCrop: CropStraightenParams = useMemo(() => {
    if (activePhotoKey && cropByPhotoKey[activePhotoKey]) {
      return cropByPhotoKey[activePhotoKey];
    }
    return defaultCropForImage(
      loadedImage?.origWidth ?? 4,
      loadedImage?.origHeight ?? 3
    );
  }, [
    activePhotoKey,
    cropByPhotoKey,
    loadedImage?.origWidth,
    loadedImage?.origHeight,
  ]);

  const handleChangeActiveCrop = useCallback(
    (next: CropStraightenParams) => {
      if (!activePhotoKey) return;
      setCropByPhotoKey((prev) => ({
        ...prev,
        [activePhotoKey]: next,
      }));
    },
    [activePhotoKey]
  );

  const handleRotateActiveStill90Cw = useCallback(() => {
    if (!loadedImage || !activePhotoKey) return;
    const cur =
      cropByPhotoKey[activePhotoKey] ??
      defaultCropForImage(loadedImage.origWidth, loadedImage.origHeight);
    const nextQt = (cur.quarterTurnsCw + 90) % 360;
    const swapped = nextQt === 90 || nextQt === 270;
    const rotW = swapped ? loadedImage.proxyHeight : loadedImage.proxyWidth;
    const rotH = swapped ? loadedImage.proxyWidth : loadedImage.proxyHeight;
    const nextPostRotAspect = rotW / Math.max(1, rotH);

    if (cur.aspectPreset !== "free") {
      const nextLandscape =
        cur.aspectPreset === "original"
          ? nextPostRotAspect >= 1
          : !cur.aspectLandscape;
      const box = computeCenteredPresetCropBox(
        cur.aspectPreset,
        nextLandscape,
        nextPostRotAspect
      );
      setCropByPhotoKey((prev) => ({
        ...prev,
        [activePhotoKey]: {
          ...cur,
          ...box,
          quarterTurnsCw: nextQt,
          aspectLandscape: nextLandscape,
        },
      }));
    } else {
      setCropByPhotoKey((prev) => ({
        ...prev,
        [activePhotoKey]: {
          ...cur,
          quarterTurnsCw: nextQt,
        },
      }));
    }
  }, [loadedImage, activePhotoKey, cropByPhotoKey]);

  // Filmstrip Star Rating & Reject Culling handlers
  const handleSetPhotoRating = useCallback(
    (photoKey: string, rating: number, toggleIfSame = false) => {
      if (!photoKey) return;
      const clamped = Math.min(5, Math.max(0, Math.round(rating)));
      setPhotoCullMap((prev) => {
        const cur = prev[photoKey] ?? { rating: 0, rejected: false };
        const nextRating =
          toggleIfSame && cur.rating === clamped ? 0 : clamped;
        return {
          ...prev,
          [photoKey]: {
            rating: nextRating,
            rejected: nextRating > 0 ? false : cur.rejected,
          },
        };
      });
    },
    []
  );

  const handleTogglePhotoRejected = useCallback((photoKey: string) => {
    if (!photoKey) return;
    setPhotoCullMap((prev) => {
      const cur = prev[photoKey] ?? { rating: 0, rejected: false };
      return {
        ...prev,
        [photoKey]: {
          ...cur,
          rejected: !cur.rejected,
        },
      };
    });
  }, []);

  // Increment active Event Session's `printCount` whenever prints complete
  const recordEventPrints = useCallback((copiesCount: number) => {
    const cur = activeEventSessionRef.current;
    if (!cur) return;
    const delta = Math.max(1, Math.round(copiesCount || 1));
    const nextSession: EventSession = {
      ...cur,
      printCount: cur.printCount + delta,
    };
    activeEventSessionRef.current = nextSession;
    setActiveEventSession(nextSession);
    setEventSessions((prev) =>
      prev.map((s) => (s.id === nextSession.id ? nextSession : s))
    );
    chromaApi.updateEventSession(nextSession).catch(() => {});
  }, []);

  // Restore full Event Session state (and isolated session snapshots / counter) in one click
  const applyEventSessionToWorkspace = useCallback(
    async (session: EventSession, isBrandNew = false) => {
      restoringSessionRef.current = true;
      try {
        setActiveEventSession(session);
        activeEventSessionRef.current = session;
        setLiveOutputDir(session.outputFolder);
        setLiveWatchDir(session.hotFolder);
        setFineTune(session.fineTuneState);
        setPhotoCullMap(session.photoCull ?? {});
        setActiveCustomPresetId(null);

        // Session Snapshot & Viewport Isolation:
        // - New Event starts completely clean (`Captured Snapshots (0)`, counter -> 0 / next #001)
        // - Switching existing events restores only that session's snapshots & highest shot counter
        const restoredStrip = isBrandNew
          ? []
          : restoreFilmstripFromSession(session.capturedSnapshots);
        const highestShot = restoredStrip.reduce(
          (maxIdx, item) => Math.max(maxIdx, item.shotIndex),
          0
        );
        const restoredCounter = isBrandNew
          ? 0
          : Math.max(session.shotCounter ?? 0, highestShot);

        setLiveFilmstrip(restoredStrip);
        setSnapshotCounter(restoredCounter);
        setActiveLiveShotIndex(null);
        setLoadedImage(null);
        setLocalSourcePath(null);
        setProposals([]);
        setAiRefinement(null);
        setInspectingStillWhileLive(false);
        setLiveStatus((prev) => ({ ...prev, shotsCaptured: restoredCounter }));
        setTetherSession((prev) =>
          prev.connected
            ? { ...prev, shotsCaptured: restoredCounter }
            : prev
        );
        chromaApi
          .resetLiveSessionRuntime(restoredCounter, true)
          .catch(() => {});
        chromaApi
          .getGuestDeliveryStatus()
          .then(setDeliveryStatus)
          .catch(() => {});

        if (session.selectedPrinter) {
          setLiveAutoPrintJob((prev) => ({
            ...prev,
            printerName: session.selectedPrinter,
          }));
          setSettings((prev) => ({
            ...prev,
            lastPrinterName: session.selectedPrinter,
            lastEventSessionId: session.id,
          }));
        } else {
          setSettings((prev) => ({
            ...prev,
            lastEventSessionId: session.id,
          }));
        }

        const gp = session.activeGradePreset;
        if (gp.mode === "adaptive") {
          setEditGradeMode("adaptive");
          setAdaptiveStyle(gp.style);
          setAdaptiveSkinProt(gp.skinProtection);
          setLiveGradeMode("adaptive");
          setActiveSavedLookId(null);
          setActiveTab((prev) => (prev === "reference" ? "edit" : prev));
        } else if (gp.mode === "custom_lut") {
          setEditGradeMode("custom_lut");
          setSelectedCustomLutId(gp.lutId);
          setAdaptiveSkinProt(gp.skinProtection);
          setLiveGradeMode("custom_lut");
          setActiveSavedLookId(null);
          setActiveTab((prev) => (prev === "reference" ? "edit" : prev));
        } else {
          setRefColorMatch(gp.colorMatch);
          setRefToneMatch(gp.toneMatch);
          setRefSkinProt(gp.skinProtection);
          setLiveGradeMode("reference");
          setActiveSavedLookId(gp.savedLookId);
          if (gp.savedLookId) {
            try {
              const refPayload = await chromaApi.selectSavedLook(
                gp.savedLookId
              );
              setReference(refPayload);
            } catch {
              // Saved look may have been deleted; keep sliders
            }
          }
        }

        setActiveOverlayPresetId(session.overlayPresetId);
        if (session.overlayPresetId) {
          try {
            const loadedOverlay = await chromaApi.loadOverlayPreset(
              session.overlayPresetId
            );
            const nextQr =
              session.qrUrlTemplate || loadedOverlay.qrUrlTemplate || "";
            setOverlayConfig({
              ...loadedOverlay,
              qrUrlTemplate: nextQr,
              enableQr: Boolean(nextQr.trim()) || loadedOverlay.enableQr,
            });
          } catch {
            setActiveOverlayPresetId(null);
            setOverlayConfig((prev) => ({
              ...prev,
              qrUrlTemplate: session.qrUrlTemplate,
              enableQr: Boolean(session.qrUrlTemplate.trim()),
            }));
          }
        } else {
          setOverlayConfig({
            ...DEFAULT_OVERLAY_CONFIG,
            qrUrlTemplate: session.qrUrlTemplate,
            enableQr: Boolean(session.qrUrlTemplate.trim()),
          });
        }
      } finally {
        window.setTimeout(() => {
          restoringSessionRef.current = false;
        }, 120);
      }
    },
    []
  );

  // Boot: load settings, saved looks, custom LUTs, custom presets, overlay presets, live/tether status, and Event Sessions
  useEffect(() => {
    Promise.all([
      chromaApi.getAppSettings().catch(() => null),
      chromaApi.listEventSessions().catch(() => [] as EventSession[]),
    ]).then(([s, sessions]) => {
      setEventSessions(sessions);
      if (s) {
        setSettings(s);
        if (s.lastLiveWatchDir) setLiveWatchDir(s.lastLiveWatchDir);
        if (s.lastLiveOutputDir) setLiveOutputDir(s.lastLiveOutputDir);
        if (s.lastPrinterName || s.lastPaperSize) {
          setLiveAutoPrintJob((prev) => ({
            ...prev,
            printerName: s.lastPrinterName || prev.printerName,
            paperSize: ([
              "4x6",
              "5x7",
              "6x8",
              "a4",
              "letter",
              "printer_default",
            ].includes(s.lastPaperSize)
              ? s.lastPaperSize
              : prev.paperSize) as PaperSizePreset,
          }));
        }
        if (s.lastEventSessionId) {
          const matched = sessions.find(
            (ev) => ev.id === s.lastEventSessionId
          );
          if (matched) {
            void applyEventSessionToWorkspace(matched);
          }
        }
      }
    });

    chromaApi.listSavedLooks().then(setSavedLooks).catch(() => {});
    chromaApi
      .getPrintQueueSnapshot()
      .then(setPrintQueueSnapshot)
      .catch(() => {});
    chromaApi
      .getGuestDeliveryStatus()
      .then(setDeliveryStatus)
      .catch(() => {});
    chromaApi
      .isLiveWallWindowOpen()
      .then(setLiveWallOpen)
      .catch(() => {});
    chromaApi
      .listCustomCubeLuts()
      .then((luts) => {
        setCustomLuts(luts);
        if (luts.length > 0) {
          setSelectedCustomLutId((prev) => prev ?? luts[0].id);
        }
      })
      .catch(() => {});
    chromaApi.listCustomPresets().then(setCustomPresets).catch(() => {});
    chromaApi.listOverlayPresets().then(setOverlayPresets).catch(() => {});
    chromaApi.getLiveCaptureStatus().then(setLiveStatus).catch(() => {});
    chromaApi.getTetherSessionStatus().then(setTetherSession).catch(() => {});
  }, [applyEventSessionToWorkspace]);

  // Lazily extract fast thumbnails for Opened Folder filmstrip (first 40 items)
  useEffect(() => {
    if (folderItems.length === 0) return;
    let cancelled = false;
    const queue = folderItems
      .slice(0, 40)
      .filter((it) => !folderThumbs[it.path]);
    if (queue.length === 0) return;

    (async () => {
      for (const item of queue) {
        if (cancelled) break;
        try {
          const thumb = await chromaApi.extractThumbnail(item.path, 180);
          if (!cancelled) {
            setFolderThumbs((prev) => ({
              ...prev,
              [item.path]: thumb.dataUrl,
            }));
          }
        } catch {
          // Skip unreadable files gracefully
        }
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [folderItems]);

  // Load PNG data-URL previews whenever landscape/portrait frame or logo paths change
  useEffect(() => {
    let cancelled = false;
    const syncSlot = async (
      path: string | null,
      key: "landscapeFrame" | "portraitFrame" | "logo"
    ) => {
      if (!path) {
        setOverlayAssets((prev) => ({ ...prev, [key]: null }));
        return;
      }
      try {
        const asset = await chromaApi.loadOverlayAssetPreview(path);
        if (!cancelled) {
          setOverlayAssets((prev) => ({ ...prev, [key]: asset }));
        }
      } catch (err) {
        if (!cancelled) showToast(String(err), true);
      }
    };
    syncSlot(overlayConfig.landscapeFramePath, "landscapeFrame");
    syncSlot(overlayConfig.portraitFramePath, "portraitFrame");
    syncSlot(overlayConfig.logoPath, "logo");
    return () => {
      cancelled = true;
    };
  }, [
    overlayConfig.landscapeFramePath,
    overlayConfig.portraitFramePath,
    overlayConfig.logoPath,
    showToast,
  ]);

  const effectivePreviewQrTemplate = useMemo(() => {
    const qrSrc = deliveryStatus?.config.qrSource ?? "google_drive";
    if (qrSrc === "google_drive") {
      const linkMode = deliveryStatus?.config.gdriveLinkMode ?? "file_view";
      if (linkMode === "event_folder") {
        return (
          activeEventSession?.driveFolderUrl ||
          statusDriveFallbackUrl(deliveryStatus) ||
          "https://drive.google.com/drive/folders/event_album_preview"
        );
      }

      // Per-photo direct link preview: check if active inspected photo already has a claimed Drive fileId
      const jobs = deliveryStatus?.gdrive.jobs ?? [];
      let matchedId: string | null = null;
      let matchedUrl: string | null = null;
      if (activePhotoKey) {
        for (let i = jobs.length - 1; i >= 0; i--) {
          const j = jobs[i];
          if (j.sourceKey === activePhotoKey || j.filePath === activePhotoKey) {
            matchedId = j.targetFileId;
            matchedUrl = j.webUrl;
            break;
          }
        }
      }
      if (linkMode === "direct_download") {
        return `https://drive.google.com/uc?export=download&id=${
          matchedId || "1PhotoDirectPreviewId"
        }`;
      }
      if (matchedUrl && !matchedUrl.includes("/drive/folders/")) {
        return matchedUrl;
      }
      return `https://drive.google.com/file/d/${
        matchedId || "1PhotoDirectPreviewId"
      }/view`;
    }
    if (qrSrc === "local_wifi") {
      const base =
        deliveryStatus?.wifi.baseUrl || "http://192.168.1.100:8787";
      return `${base}/p/p_preview01`;
    }
    return overlayConfig.qrUrlTemplate;
  }, [
    deliveryStatus,
    activePhotoKey,
    activeEventSession?.driveFolderUrl,
    overlayConfig.qrUrlTemplate,
  ]);

  // Generate crisp QR preview in Rust whenever QR settings or active filename/shotIndex change
  useEffect(() => {
    if (!overlayConfig.enableQr || !effectivePreviewQrTemplate.trim()) {
      setOverlayAssets((prev) => ({ ...prev, qrPreview: null }));
      return;
    }
    let cancelled = false;
    const timer = setTimeout(() => {
      const sampleName = loadedImage?.sourceLabel || "DSC_0001.JPG";
      const shotNum = activeLiveShotIndex ?? 1;
      chromaApi
        .generateQrPreview({
          urlTemplate: effectivePreviewQrTemplate,
          sampleFileName: sampleName,
          shotIndex: shotNum,
          sizePct: overlayConfig.qrSizePct,
          fgHex: overlayConfig.qrFgHex,
          bgHex: overlayConfig.qrBgHex,
          quietModules: overlayConfig.qrQuietModules,
          roundedCard: overlayConfig.qrRoundedCard,
          ecLevel: overlayConfig.qrEcLevel,
        })
        .then((qr) => {
          if (!cancelled) {
            setOverlayAssets((prev) => ({ ...prev, qrPreview: qr }));
          }
        })
        .catch(() => {
          if (!cancelled) {
            setOverlayAssets((prev) => ({ ...prev, qrPreview: null }));
          }
        });
    }, 120);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [
    overlayConfig.enableQr,
    effectivePreviewQrTemplate,
    overlayConfig.qrSizePct,
    overlayConfig.qrFgHex,
    overlayConfig.qrBgHex,
    overlayConfig.qrQuietModules,
    overlayConfig.qrRoundedCard,
    overlayConfig.qrEcLevel,
    loadedImage?.sourceLabel,
    activeLiveShotIndex,
  ]);

  // Active GradeSpec used by preview, .cube export, Live Capture, Save Photo, and Print
  const activeGradeSpec: GradeSpec = useMemo(() => {
    const wantRef =
      activeTab === "reference" ||
      (activeTab === "live" && liveGradeMode === "reference");
    if (wantRef && reference) {
      return {
        mode: "reference",
        colorMatch: refColorMatch,
        toneMatch: refToneMatch,
        skinProtection: refSkinProt,
      };
    }

    const effectiveCustomId = selectedCustomLutId ?? customLuts[0]?.id ?? "";
    const wantCustomLut =
      (activeTab === "edit" && editGradeMode === "custom_lut") ||
      (activeTab === "live" && liveGradeMode === "custom_lut") ||
      (activeTab === "batch" && editGradeMode === "custom_lut");
    if (wantCustomLut && effectiveCustomId) {
      return {
        mode: "custom_lut",
        lutId: effectiveCustomId,
        skinProtection: adaptiveSkinProt,
      };
    }

    return {
      mode: "adaptive",
      style: adaptiveStyle,
      skinProtection: adaptiveSkinProt,
    };
  }, [
    activeTab,
    editGradeMode,
    liveGradeMode,
    selectedCustomLutId,
    customLuts,
    reference,
    refColorMatch,
    refToneMatch,
    refSkinProt,
    adaptiveStyle,
    adaptiveSkinProt,
  ]);

  const currentEventGradePreset: EventGradePreset = useMemo(() => {
    if (activeGradeSpec.mode === "reference") {
      return {
        mode: "reference",
        savedLookId: activeSavedLookId,
        colorMatch: refColorMatch,
        toneMatch: refToneMatch,
        skinProtection: refSkinProt,
      };
    }
    if (activeGradeSpec.mode === "custom_lut") {
      return {
        mode: "custom_lut",
        lutId: activeGradeSpec.lutId,
        skinProtection: activeGradeSpec.skinProtection,
      };
    }
    return {
      mode: "adaptive",
      style: adaptiveStyle,
      skinProtection: adaptiveSkinProt,
    };
  }, [
    activeGradeSpec,
    activeSavedLookId,
    refColorMatch,
    refToneMatch,
    refSkinProt,
    adaptiveStyle,
    adaptiveSkinProt,
  ]);

  // Imported .cube LUT & Custom Preset ("My Presets") handlers
  const handleImportCustomLut = useCallback(async () => {
    const path = await chromaApi.pickCubeFile("Import 3D LUT (.cube)");
    if (!path) return;
    try {
      const meta = await chromaApi.importCustomCubeLut(path);
      setCustomLuts((prev) =>
        [...prev.filter((l) => l.id !== meta.id), meta].sort((a, b) =>
          a.name.localeCompare(b.name)
        )
      );
      setSelectedCustomLutId(meta.id);
      setEditGradeMode("custom_lut");
      if (activeTab === "live") {
        setLiveGradeMode("custom_lut");
      }
      setActiveCustomPresetId(null);
      showToast(`Imported 3D LUT "${meta.name}" (${meta.originalSize}³)`);
    } catch (err) {
      showToast(String(err), true);
    }
  }, [activeTab, showToast]);

  const handleDeleteCustomLut = useCallback(
    async (lutId: string) => {
      try {
        await chromaApi.deleteCustomCubeLut(lutId);
        const remaining = customLuts.filter((l) => l.id !== lutId);
        setCustomLuts(remaining);
        if (selectedCustomLutId === lutId) {
          setSelectedCustomLutId(remaining[0]?.id ?? null);
          if (remaining.length === 0) {
            setEditGradeMode("adaptive");
            if (liveGradeMode === "custom_lut") {
              setLiveGradeMode("adaptive");
            }
          }
        }
        showToast("Removed imported .cube LUT");
      } catch (err) {
        showToast(String(err), true);
      }
    },
    [customLuts, selectedCustomLutId, liveGradeMode, showToast]
  );

  const handleApplyCustomPreset = useCallback(
    async (preset: CustomPreset) => {
      setActiveCustomPresetId(preset.id);
      setFineTune(preset.fineTune);
      const g = preset.grade;
      if (g.mode === "adaptive") {
        setEditGradeMode("adaptive");
        setLiveGradeMode("adaptive");
        setAdaptiveStyle(g.style);
        setAdaptiveSkinProt(g.skinProtection);
      } else if (g.mode === "custom_lut") {
        setEditGradeMode("custom_lut");
        setLiveGradeMode("custom_lut");
        setSelectedCustomLutId(g.lutId);
        setAdaptiveSkinProt(g.skinProtection);
      } else {
        setLiveGradeMode("reference");
        setRefColorMatch(g.colorMatch);
        setRefToneMatch(g.toneMatch);
        setRefSkinProt(g.skinProtection);
        setActiveSavedLookId(g.savedLookId);
        if (g.savedLookId) {
          try {
            const payload = await chromaApi.selectSavedLook(g.savedLookId);
            setReference(payload);
          } catch {
            // Keep slider state if look was deleted
          }
        }
      }
      showToast(`Applied preset "${preset.name}"`);
    },
    [showToast]
  );

  const handleSaveCustomPreset = useCallback(
    async (name: string) => {
      const saved = await chromaApi.saveCustomPreset(
        name,
        currentEventGradePreset,
        fineTune
      );
      setCustomPresets((prev) =>
        [...prev, saved].sort((a, b) => a.name.localeCompare(b.name))
      );
      setActiveCustomPresetId(saved.id);
      showToast(`Saved "${saved.name}" to My Presets`);
    },
    [currentEventGradePreset, fineTune, showToast]
  );

  const handleDeleteCustomPreset = useCallback(
    async (id: string) => {
      await chromaApi.deleteCustomPreset(id);
      setCustomPresets((prev) => prev.filter((p) => p.id !== id));
      if (activeCustomPresetId === id) {
        setActiveCustomPresetId(null);
      }
    },
    [activeCustomPresetId]
  );

  // Debounced auto-sync of workspace tweaks, culling flags & session snapshots into the active Event Session
  useEffect(() => {
    const cur = activeEventSessionRef.current;
    if (!cur || restoringSessionRef.current) return;

    const timer = window.setTimeout(() => {
      const latest = activeEventSessionRef.current;
      if (!latest || restoringSessionRef.current) return;
      const highestShot = liveFilmstrip.reduce(
        (m, it) => Math.max(m, it.shotIndex),
        0
      );
      const nextSession: EventSession = {
        ...latest,
        outputFolder: liveOutputDir.trim(),
        hotFolder: liveWatchDir.trim(),
        activeGradePreset: currentEventGradePreset,
        fineTuneState: fineTune,
        overlayPresetId: activeOverlayPresetId,
        qrUrlTemplate: overlayConfig.qrUrlTemplate.trim(),
        selectedPrinter:
          liveAutoPrintJob.printerName.trim() || latest.selectedPrinter,
        photoCull: photoCullMap,
        capturedSnapshots: serializeSnapshotsForSession(liveFilmstrip),
        shotCounter: Math.max(snapshotCounter, highestShot),
      };
      activeEventSessionRef.current = nextSession;
      setActiveEventSession(nextSession);
      setEventSessions((prev) =>
        prev.map((s) => (s.id === nextSession.id ? nextSession : s))
      );
      chromaApi.updateEventSession(nextSession).catch(() => {});
    }, 450);

    return () => window.clearTimeout(timer);
  }, [
    liveOutputDir,
    liveWatchDir,
    currentEventGradePreset,
    fineTune,
    activeOverlayPresetId,
    overlayConfig.qrUrlTemplate,
    liveAutoPrintJob.printerName,
    photoCullMap,
    liveFilmstrip,
    snapshotCounter,
  ]);

  const flushOutgoingSessionSnapshots = useCallback(async () => {
    const outgoing = activeEventSessionRef.current;
    if (!outgoing || restoringSessionRef.current) return;
    const highestShot = liveFilmstrip.reduce(
      (m, it) => Math.max(m, it.shotIndex),
      0
    );
    const snapshot: EventSession = {
      ...outgoing,
      outputFolder: liveOutputDir.trim(),
      hotFolder: liveWatchDir.trim(),
      activeGradePreset: currentEventGradePreset,
      fineTuneState: fineTune,
      overlayPresetId: activeOverlayPresetId,
      qrUrlTemplate: overlayConfig.qrUrlTemplate.trim(),
      selectedPrinter:
        liveAutoPrintJob.printerName.trim() || outgoing.selectedPrinter,
      photoCull: photoCullMap,
      capturedSnapshots: serializeSnapshotsForSession(liveFilmstrip),
      shotCounter: Math.max(snapshotCounter, highestShot),
    };
    setEventSessions((prev) =>
      prev.map((s) => (s.id === snapshot.id ? snapshot : s))
    );
    await chromaApi.updateEventSession(snapshot).catch(() => {});
  }, [
    liveFilmstrip,
    snapshotCounter,
    liveOutputDir,
    liveWatchDir,
    currentEventGradePreset,
    fineTune,
    activeOverlayPresetId,
    overlayConfig.qrUrlTemplate,
    liveAutoPrintJob.printerName,
    photoCullMap,
  ]);

  const handleCreateEventSession = async (req: CreateEventSessionRequest) => {
    await flushOutgoingSessionSnapshots();
    const created = await chromaApi.createEventSession(req);
    setEventSessions((prev) => [
      created,
      ...prev.filter((s) => s.id !== created.id),
    ]);
    await applyEventSessionToWorkspace(created, true);
    showToast(`Created "${created.name}" — ready for shot #001`);
  };

  const handleSwitchEventSession = async (id: string | null) => {
    await flushOutgoingSessionSnapshots();
    if (!id) {
      setActiveEventSession(null);
      activeEventSessionRef.current = null;
      setLiveFilmstrip([]);
      setSnapshotCounter(0);
      setActiveLiveShotIndex(null);
      setLoadedImage(null);
      setLocalSourcePath(null);
      setInspectingStillWhileLive(false);
      chromaApi.resetLiveSessionRuntime(0, true).catch(() => {});
      chromaApi
        .getGuestDeliveryStatus()
        .then(setDeliveryStatus)
        .catch(() => {});
      const nextSettings: AppSettings = {
        ...settings,
        lastEventSessionId: null,
      };
      setSettings(nextSettings);
      chromaApi.updateAppSettings(nextSettings).catch(() => {});
      showToast("Detached from event workspace");
      return;
    }
    try {
      const loaded = await chromaApi.loadEventSession(id);
      setEventSessions((prev) =>
        prev.map((s) => (s.id === loaded.id ? loaded : s))
      );
      await applyEventSessionToWorkspace(loaded, false);
      showToast(`Switched to "${loaded.name}"`);
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const handleDeleteEventSession = async (id: string) => {
    try {
      await chromaApi.deleteEventSession(id);
      setEventSessions((prev) => prev.filter((s) => s.id !== id));
      if (activeEventSession?.id === id) {
        setActiveEventSession(null);
        activeEventSessionRef.current = null;
      }
      showToast("Deleted event workspace");
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const requiredBoothPoses =
    boothLayout === "single_shot"
      ? 1
      : boothLayout === "two_up"
      ? 2
      : boothLayout === "double_strip_3"
      ? 3
      : 4;

  // Live Capture dynamic settings bundle
  const currentLiveDynamicSettings: LiveCaptureDynamicSettings = useMemo(
    () => ({
      grade: activeGradeSpec,
      fineTune,
      overlay: overlayConfig,
      behavior: liveBehavior,
      exportFormat: liveExportFormat,
      jpegQuality: liveJpegQuality,
      autoPrint: liveAutoPrint,
      printConfig: liveAutoPrint ? liveAutoPrintJob : null,
      manualRotationDeg: liveManualRotationDeg,
      suppressIndividualAutoPrint:
        boothSequenceActive && requiredBoothPoses > 1,
    }),
    [
      activeGradeSpec,
      fineTune,
      overlayConfig,
      liveBehavior,
      liveExportFormat,
      liveJpegQuality,
      liveAutoPrint,
      liveAutoPrintJob,
      liveManualRotationDeg,
      boothSequenceActive,
      requiredBoothPoses,
    ]
  );

  const liveDynamicSettingsRef = useRef<LiveCaptureDynamicSettings>(
    currentLiveDynamicSettings
  );
  liveDynamicSettingsRef.current = currentLiveDynamicSettings;
  const liveOutputDirRef = useRef<string>(liveOutputDir);
  liveOutputDirRef.current = liveOutputDir;

  // Sync dynamic settings live to active background camera watcher & USB PTP tether session whenever tweaked
  useEffect(() => {
    if (!liveStatus.running && !tetherSession.connected) return;
    chromaApi
      .updateLiveCaptureSettings(currentLiveDynamicSettings)
      .catch(() => {});
  }, [liveStatus.running, tetherSession.connected, currentLiveDynamicSettings]);

  const boothLayoutRef = useRef<PhotoBoothLayoutKind>(boothLayout);
  boothLayoutRef.current = boothLayout;
  const boothCountdownSecRef = useRef<PhotoBoothCountdownSec>(boothCountdownSec);
  boothCountdownSecRef.current = boothCountdownSec;
  const boothBgHexRef = useRef<string>(boothBgHex);
  boothBgHexRef.current = boothBgHex;
  const boothCutMarksRef = useRef<boolean>(boothCutMarks);
  boothCutMarksRef.current = boothCutMarks;

  const finalizePhotoBoothSequence = useCallback(
    async (poses: Array<{ sourcePath: string; thumbDataUrl: string }>) => {
      setBoothAssembling(true);
      setBoothSecondsLeft(null);
      try {
        const nextIdx =
          Math.max(snapshotCounter, liveStatus.shotsCaptured) + 1;
        setSnapshotCounter(nextIdx);
        const res = await chromaApi.composePhotoboothSheet({
          posePaths: poses.map((p) => p.sourcePath),
          options: {
            layout: boothLayoutRef.current,
            backgroundHex: boothBgHexRef.current,
            drawCenterCutMarks: boothCutMarksRef.current,
          },
          outputDir: liveOutputDirRef.current.trim() || null,
          shotIndex: nextIdx,
          settings: {
            ...liveDynamicSettingsRef.current,
            suppressIndividualAutoPrint: false,
          },
        });

        setLoadedImage(res.imagePayload);
        setLocalSourcePath(res.sourcePath);
        setProposals(res.imagePayload.proposals);
        setActiveLiveShotIndex(res.shotIndex);

        const boothItem: LiveFilmstripItem = {
          shotIndex: res.shotIndex,
          sourcePath: res.sourcePath,
          fileName: res.fileName,
          isRaw: false,
          thumbDataUrl: res.thumbDataUrl,
          imagePayload: res.imagePayload,
          status: res.savedPath ? "saved" : "pending",
          savedPath: res.savedPath,
          cleanPath: null,
          printed: Boolean(res.queuedPrintJob),
        };
        setLiveFilmstrip((prev) => [boothItem, ...prev].slice(0, 60));

        if (res.printError) {
          showToast(`Booth saved, print error: ${res.printError}`, true);
        } else if (res.queuedPrintJob) {
          showToast(
            `Photo Booth 4×6 queued on ${res.queuedPrintJob.targetPrinter}`
          );
        } else if (res.savedPath) {
          showToast(`Photo Booth 4×6 saved (${res.fileName})`);
        } else {
          setInspectingStillWhileLive(true);
          showToast("Photo Booth 4×6 composite ready");
        }
      } catch (err) {
        showToast(String(err), true);
      } finally {
        setBoothAssembling(false);
        setBoothSequenceActive(false);
        boothSequenceActiveRef.current = false;
        setBoothCapturedPoses([]);
        boothCapturedPosesRef.current = [];
        setBoothSecondsLeft(null);
      }
    },
    [snapshotCounter, liveStatus.shotsCaptured, showToast]
  );

  const ingestCapturedBoothPose = useCallback(
    (sourcePath: string, thumbDataUrl: string) => {
      const reqCount =
        boothLayoutRef.current === "single_shot"
          ? 1
          : boothLayoutRef.current === "two_up"
          ? 2
          : boothLayoutRef.current === "double_strip_3"
          ? 3
          : 4;
      const nextPoses = [
        ...boothCapturedPosesRef.current,
        { sourcePath, thumbDataUrl },
      ];
      boothCapturedPosesRef.current = nextPoses;
      setBoothCapturedPoses(nextPoses);
      setInspectingStillWhileLive(false);

      if (nextPoses.length >= reqCount) {
        void finalizePhotoBoothSequence(nextPoses.slice(0, reqCount));
      } else {
        const sec = boothCountdownSecRef.current;
        setBoothSecondsLeft(sec > 0 ? sec : 1);
      }
    },
    [finalizePhotoBoothSequence]
  );

  const handleAbortBoothSequence = useCallback(() => {
    setBoothSequenceActive(false);
    boothSequenceActiveRef.current = false;
    setBoothSecondsLeft(null);
    setBoothCapturedPoses([]);
    boothCapturedPosesRef.current = [];
    setBoothAssembling(false);
    showToast("Photo Booth sequence cancelled");
  }, [showToast]);

  const handleStartBoothSequence = useCallback(() => {
    if (
      !tetherSession.connected &&
      !activeFeedSelection &&
      !liveStatus.running
    ) {
      showToast(
        "Connect a USB camera, start Live Feed, or start Hot Folder watching first.",
        true
      );
      return;
    }
    setInspectingStillWhileLive(false);
    setBoothCapturedPoses([]);
    boothCapturedPosesRef.current = [];
    setBoothAssembling(false);
    setBoothSequenceActive(true);
    boothSequenceActiveRef.current = true;
    setBoothSecondsLeft(boothCountdownSec > 0 ? boothCountdownSec : 1);
  }, [
    tetherSession.connected,
    activeFeedSelection,
    liveStatus.running,
    boothCountdownSec,
    showToast,
  ]);

  // Countdown tick timer for Photo Booth Mode
  useEffect(() => {
    if (!boothSequenceActive || boothSecondsLeft === null) return;
    if (boothSecondsLeft > 0) {
      const timer = window.setTimeout(() => {
        setBoothSecondsLeft((prev) => (prev !== null ? prev - 1 : null));
      }, 1000);
      return () => window.clearTimeout(timer);
    }

    // Countdown hit 0 -> flash shutter & trigger active camera capture
    setBoothSecondsLeft(null);
    setBoothFlashActive(true);
    const flashTimer = window.setTimeout(
      () => setBoothFlashActive(false),
      200
    );

    if (tetherSession.connected) {
      chromaApi.triggerTetherShutter().catch((err) => {
        showToast(String(err), true);
        handleAbortBoothSequence();
      });
    } else if (activeFeedSelection) {
      window.dispatchEvent(new CustomEvent("cb-trigger-snapshot"));
    }

    return () => window.clearTimeout(flashTimer);
  }, [
    boothSequenceActive,
    boothSecondsLeft,
    tetherSession.connected,
    activeFeedSelection,
    handleAbortBoothSequence,
    showToast,
  ]);

  // Subscribe to Live Camera Watcher, USB Tether & Production Print Queue Tauri events
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const track = (p: Promise<() => void>) => {
      p.then((u) => {
        if (disposed) {
          u();
        } else {
          unlisteners.push(u);
        }
      }).catch(() => {});
    };

    track(
      chromaApi.onCameraPhotoDetected((ev) => {
        setDetectingFileName(ev.fileName);
      })
    );

    track(
      chromaApi.onCameraPhotoLoaded((ev) => {
        setDetectingFileName(null);

        if (boothSequenceActiveRef.current) {
          ingestCapturedBoothPose(ev.sourcePath, ev.thumbDataUrl);
          return;
        }

        setLoadedImage(ev.imagePayload);
        setLocalSourcePath(ev.sourcePath);
        setProposals(ev.imagePayload.proposals);
        setAiRefinement(null);
        setActiveLiveShotIndex(ev.shotIndex);

        setLiveStatus((prev) => ({
          ...prev,
          shotsCaptured: Math.max(prev.shotsCaptured, ev.shotIndex),
        }));
        setTetherSession((prev) =>
          prev.connected
            ? {
                ...prev,
                shotsCaptured: Math.max(prev.shotsCaptured, ev.shotIndex),
              }
            : prev
        );
        if (!ev.autoSaveQueued) {
          setInspectingStillWhileLive(true);
        }

        const item: LiveFilmstripItem = {
          shotIndex: ev.shotIndex,
          sourcePath: ev.sourcePath,
          fileName: ev.fileName,
          isRaw: ev.isRaw,
          thumbDataUrl: ev.thumbDataUrl,
          imagePayload: ev.imagePayload,
          status: ev.autoSaveQueued ? "saving" : "pending",
          savedPath: null,
          cleanPath: null,
          printed: false,
        };
        setLiveFilmstrip((prev) =>
          [item, ...prev.filter((it) => it.shotIndex !== item.shotIndex)].slice(
            0,
            60
          )
        );

        if (!ev.autoSaveQueued && pendingTetherPrintJobRef.current) {
          const queuedJob = pendingTetherPrintJobRef.current;
          pendingTetherPrintJobRef.current = null;
          setBusyQuickPrinting(true);
          const outDir = liveOutputDirRef.current.trim();
          const dyn = liveDynamicSettingsRef.current;
          (async () => {
            try {
              if (outDir) {
                const savedRes = await chromaApi.saveLivePhoto(
                  ev.sourcePath,
                  outDir,
                  ev.shotIndex,
                  { ...dyn, autoPrint: false }
                );
                setLiveFilmstrip((prev) =>
                  prev.map((it) =>
                    it.shotIndex === ev.shotIndex
                      ? {
                          ...it,
                          status: "saved",
                          savedPath: savedRes.savedPath,
                          cleanPath: savedRes.cleanPath,
                        }
                      : it
                  )
                );
              }
              const rep = await chromaApi.printImage({
                alreadyRenderedPath: null,
                sourcePath: ev.sourcePath,
                grade: dyn.grade,
                fineTune: dyn.fineTune,
                overlay: dyn.overlay,
                printJob: queuedJob,
                shotIndex: ev.shotIndex,
              });
              setLiveFilmstrip((prev) =>
                prev.map((it) =>
                  it.shotIndex === ev.shotIndex ? { ...it, printed: true } : it
                )
              );
              if (rep.warning) {
                showToast(rep.warning, true);
              } else {
                showToast(
                  `Queued on ${rep.printerName}${
                    rep.borderlessApplied ? " (Borderless)" : ""
                  }`
                );
              }
            } catch (err) {
              showToast(String(err), true);
            } finally {
              setBusyQuickPrinting(false);
            }
          })();
        }
      })
    );

    track(
      chromaApi.onCameraPhotoSaved((ev) => {
        setLiveFilmstrip((prev) =>
          prev.map((it) =>
            it.shotIndex === ev.shotIndex
              ? {
                  ...it,
                  status: "saved",
                  savedPath: ev.savedPath,
                  cleanPath: ev.cleanPath,
                }
              : it
          )
        );

        if (pendingTetherPrintJobRef.current) {
          const queuedJob = pendingTetherPrintJobRef.current;
          pendingTetherPrintJobRef.current = null;
          setBusyQuickPrinting(true);
          showToast(`Sending to ${queuedJob.printerName}...`);
          const dyn = liveDynamicSettingsRef.current;
          chromaApi
            .printImage({
              alreadyRenderedPath: null,
              sourcePath: ev.sourcePath,
              grade: dyn.grade,
              fineTune: dyn.fineTune,
              overlay: dyn.overlay,
              printJob: queuedJob,
              shotIndex: ev.shotIndex,
            })
            .then((rep) => {
              setLiveFilmstrip((prev) =>
                prev.map((it) =>
                  it.shotIndex === ev.shotIndex ? { ...it, printed: true } : it
                )
              );
              if (rep.warning) {
                showToast(rep.warning, true);
              } else {
                showToast(
                  `Queued on ${rep.printerName}${
                    rep.borderlessApplied ? " (Borderless)" : ""
                  }`
                );
              }
            })
            .catch((err) => showToast(String(err), true))
            .finally(() => setBusyQuickPrinting(false));
        } else {
          showToast(
            `Auto-saved #${String(ev.shotIndex).padStart(3, "0")} to Output Folder`
          );
        }
      })
    );

    track(
      chromaApi.onCameraPhotoPrinted((ev) => {
        if (ev.success) {
          setLiveFilmstrip((prev) =>
            prev.map((it) =>
              it.shotIndex === ev.shotIndex ? { ...it, printed: true } : it
            )
          );
          showToast(
            `Queued #${String(ev.shotIndex).padStart(3, "0")} on ${ev.printerName}`
          );
        } else {
          showToast(
            `Auto-Print failed on ${ev.printerName}: ${ev.error ?? "Printer error"}`,
            true
          );
        }
      })
    );

    track(
      chromaApi.onPrintQueueUpdated((snap) => {
        setPrintQueueSnapshot(snap);
      })
    );

    track(
      chromaApi.onGDriveStatusUpdated((gdSnap) => {
        setDeliveryStatus((prev) =>
          prev ? { ...prev, gdrive: gdSnap } : prev
        );
      })
    );

    track(
      chromaApi.onLiveWallClosed(() => {
        setLiveWallOpen(false);
      })
    );

    track(
      chromaApi.onGDriveQrFallbackWarning((msg) => {
        showToast(msg, true);
      })
    );

    track(
      chromaApi.onPrintJobCompleted((ev) => {
        if (ev.updatedSession) {
          activeEventSessionRef.current = ev.updatedSession;
          setActiveEventSession(ev.updatedSession);
          setEventSessions((prev) =>
            prev.map((s) =>
              s.id === ev.updatedSession!.id ? ev.updatedSession! : s
            )
          );
        } else {
          recordEventPrints(ev.copies);
        }

        if (ev.trayReport.lowPaperAlert) {
          showToast(
            `Low paper warning: ${ev.trayReport.remainingSheets} sheet(s) left in ${ev.printerName}`,
            true
          );
        }
      })
    );

    track(
      chromaApi.onCameraWatcherError((msg) => {
        setDetectingFileName(null);
        showToast(msg, true);
      })
    );

    track(
      chromaApi.onTetherSessionError((ev) => {
        setDetectingFileName(null);
        showToast(ev.message, true);
        if (ev.disconnected) {
          setTetherSession((prev) => ({
            ...prev,
            connected: false,
            liveViewStreaming: false,
          }));
          setInspectingStillWhileLive(false);
        }
      })
    );

    return () => {
      disposed = true;
      unlisteners.forEach((fn) => fn());
    };
  }, [ingestCapturedBoothPose, recordEventPrints, showToast]);

  // Recompute fast 17x17x17 base 3D LUT in Rust whenever target image, mode, or base match parameters change
  useEffect(() => {
    if (
      !loadedImage &&
      !liveSceneAnalysis &&
      activeGradeSpec.mode !== "custom_lut"
    ) {
      return;
    }
    let cancelled = false;
    chromaApi
      .computePreviewLut(activeGradeSpec)
      .then((lut) => {
        if (!cancelled) setPreviewLut(lut);
      })
      .catch((err) => {
        if (!cancelled) showToast(String(err), true);
      });
    return () => {
      cancelled = true;
    };
  }, [loadedImage, activeGradeSpec, aiRefinement, showToast]);

  const applyLoadedPayload = useCallback(
    (payload: LoadedImagePayload, srcPath: string | null) => {
      setLoadedImage(payload);
      setLocalSourcePath(srcPath ?? payload.sourcePath ?? null);
      setProposals(payload.proposals);
      setAiRefinement(null);
      setActiveLiveShotIndex(null);
      if (activeFeedSelection || tetherSession.connected) {
        setInspectingStillWhileLive(true);
      }
      if (editGradeMode === "adaptive") {
        const firstRec = payload.proposals.find(
          (p) => p.style === adaptiveStyle
        );
        if (firstRec) {
          setAdaptiveSkinProt(firstRec.recommendedSkinProtection);
        }
      }
    },
    [
      adaptiveStyle,
      editGradeMode,
      activeFeedSelection,
      tetherSession.connected,
    ]
  );

  const handleLoadLocalPath = useCallback(
    async (path: string) => {
      try {
        const payload = await chromaApi.loadLocalImage(path);
        applyLoadedPayload(payload, path);
      } catch (err) {
        showToast(String(err), true);
      }
    },
    [applyLoadedPayload, showToast]
  );

  const handleOpenLocalFile = async () => {
    const path = await chromaApi.pickImageFile("Open Photo or Camera RAW");
    if (path) {
      await handleLoadLocalPath(path);
    }
  };

  const handleOpenFolder = async () => {
    const folder = await chromaApi.pickFolder("Open Photo or Camera RAW Folder");
    if (!folder) return;
    try {
      const scan = await chromaApi.scanBatchFolder(folder, null, "all", false);
      setOpenedFolderDir(folder);
      setFolderThumbs({});
      setFolderItems(scan.items);
      setFilmstripCollapsed(false);
      if (scan.items.length > 0) {
        await handleLoadLocalPath(scan.items[0].path);
        showToast(
          `Loaded ${scan.items.length} photos from "${folderBaseName(folder)}"`
        );
      } else {
        showToast(
          `No supported photos or RAW files found in "${folderBaseName(folder)}".`,
          true
        );
      }
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const handleLoadReferencePath = useCallback(
    async (path: string) => {
      try {
        const refPayload = await chromaApi.loadReferenceFromPath(path);
        setReference(refPayload);
        setActiveSavedLookId(null);
        setActiveCustomPresetId(null);
        setActiveTab("reference");
        showToast(`Loaded reference still "${refPayload.name}"`);
      } catch (err) {
        showToast(String(err), true);
      }
    },
    [showToast]
  );

  // Native Tauri OS file drag-and-drop (also supports dropping .cube 3D LUT files directly!)
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    chromaApi
      .onNativeFileDrop(
        (paths, x, y) => {
          if (!paths.length) return;
          const filePath = paths[0];
          if (filePath.toLowerCase().endsWith(".cube")) {
            chromaApi
              .importCustomCubeLut(filePath)
              .then((meta) => {
                setCustomLuts((prev) =>
                  [...prev.filter((l) => l.id !== meta.id), meta].sort((a, b) =>
                    a.name.localeCompare(b.name)
                  )
                );
                setSelectedCustomLutId(meta.id);
                setEditGradeMode("custom_lut");
                setActiveTab("edit");
                showToast(
                  `Imported 3D LUT "${meta.name}" (${meta.originalSize}³)`
                );
              })
              .catch((err) => showToast(String(err), true));
            return;
          }
          const refZone = document.getElementById("cb-reference-dropzone");
          if (refZone) {
            const dpr = window.devicePixelRatio || 1;
            const cssX = x / dpr;
            const cssY = y / dpr;
            const rect = refZone.getBoundingClientRect();
            if (
              cssX >= rect.left &&
              cssX <= rect.right &&
              cssY >= rect.top &&
              cssY <= rect.bottom
            ) {
              handleLoadReferencePath(filePath);
              return;
            }
          }
          handleLoadLocalPath(filePath);
        },
        (hovering) => setIsDragHovering(hovering)
      )
      .then((fn) => {
        unlisten = fn;
      });
    return () => {
      unlisten?.();
    };
  }, [handleLoadLocalPath, handleLoadReferencePath, showToast]);

  // Global Ctrl+V / Cmd+V clipboard paste listener
  useEffect(() => {
    const onPaste = async (e: ClipboardEvent) => {
      const items = e.clipboardData?.items;
      if (!items) return;
      for (const item of Array.from(items)) {
        if (item.type.startsWith("image/")) {
          const blob = item.getAsFile();
          if (!blob) continue;
          e.preventDefault();
          try {
            const dataUrl = await blobToBase64(blob);
            if (activeTab === "reference") {
              const refPayload = await chromaApi.loadReferenceFromBytes(
                dataUrl,
                "Clipboard Still"
              );
              setReference(refPayload);
              setActiveSavedLookId(null);
              showToast("Pasted reference movie still from clipboard");
            } else {
              const imgPayload = await chromaApi.loadClipboardImage(
                dataUrl,
                "Clipboard Image"
              );
              applyLoadedPayload(imgPayload, null);
              showToast("Loaded pasted image onto canvas");
            }
          } catch (err) {
            showToast(String(err), true);
          }
          break;
        }
      }
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [activeTab, applyLoadedPayload, showToast]);

  const handlePasteButton = async () => {
    try {
      const clipItems = await navigator.clipboard.read();
      for (const ci of clipItems) {
        const imgType = ci.types.find((t) => t.startsWith("image/"));
        if (imgType) {
          const blob = await ci.getType(imgType);
          const dataUrl = await blobToBase64(blob);
          const refPayload = await chromaApi.loadReferenceFromBytes(
            dataUrl,
            "Clipboard Still"
          );
          setReference(refPayload);
          setActiveSavedLookId(null);
          showToast("Pasted reference movie still");
          return;
        }
      }
      showToast(
        "No image found on system clipboard (copy an image and press Ctrl+V).",
        true
      );
    } catch {
      showToast(
        "Press Ctrl+V (or Cmd+V) anywhere in ChromaBridge to paste an image.",
        false
      );
    }
  };

  const handleLoadSampleChart = async () => {
    try {
      const chartUrl = generateCalibrationChartDataUrl();
      const payload = await chromaApi.loadClipboardImage(
        chartUrl,
        "Calibration Test Chart"
      );
      applyLoadedPayload(payload, null);
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const handleRunAiVision = async () => {
    setBusyAi(true);
    try {
      const [refinement, updatedProposals] = await chromaApi.refineAiVision();
      setAiRefinement(refinement);
      setProposals(updatedProposals);
      showToast(`AI Scene detected: ${refinement.sceneType}`);
    } catch (err) {
      showToast(String(err), true);
    } finally {
      setBusyAi(false);
    }
  };

  // Overlay PNG slot pickers & clearers
  const handlePickOverlayPng = async (
    slot: "landscape" | "portrait" | "logo"
  ) => {
    const title =
      slot === "landscape"
        ? "Select Transparent Landscape PNG Frame"
        : slot === "portrait"
        ? "Select Transparent Portrait PNG Frame"
        : "Select Transparent PNG Logo / Watermark";
    const path = await chromaApi.pickPngFile(title);
    if (!path) return;
    if (slot === "landscape") {
      setOverlayConfig((prev) => ({
        ...prev,
        enableFrame: true,
        landscapeFramePath: path,
      }));
    } else if (slot === "portrait") {
      setOverlayConfig((prev) => ({
        ...prev,
        enableFrame: true,
        portraitFramePath: path,
      }));
    } else {
      setOverlayConfig((prev) => ({
        ...prev,
        enableLogo: true,
        logoPath: path,
      }));
    }
  };

  const handleClearOverlayPng = (slot: "landscape" | "portrait" | "logo") => {
    if (slot === "landscape") {
      setOverlayConfig((prev) => ({ ...prev, landscapeFramePath: null }));
    } else if (slot === "portrait") {
      setOverlayConfig((prev) => ({ ...prev, portraitFramePath: null }));
    } else {
      setOverlayConfig((prev) => ({ ...prev, logoPath: null }));
    }
  };

  // Live Capture handlers
  const handleStartLiveWatching = async () => {
    try {
      const st = await chromaApi.startLiveCapture({
        watchDir: liveWatchDir,
        outputDir: liveOutputDir,
        settings: currentLiveDynamicSettings,
      });
      setLiveStatus(st);
      setLiveFilmstrip([]);
      setActiveLiveShotIndex(null);
      setFilmstripCollapsed(false);
      showToast(`Live Capture watching "${liveWatchDir}"`);
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const handlePauseResumeLive = async () => {
    try {
      const st = await chromaApi.pauseLiveCapture(!liveStatus.paused);
      setLiveStatus(st);
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const handleStopLive = async () => {
    try {
      await chromaApi.stopLiveCapture();
      setLiveStatus({
        running: false,
        paused: false,
        watchDir: null,
        outputDir: null,
        shotsCaptured: 0,
      });
      setDetectingFileName(null);
      showToast("Live Capture stopped");
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const handleSelectLiveShot = useCallback(
    async (item: LiveFilmstripItem) => {
      setActiveLiveShotIndex(item.shotIndex);
      if (activeFeedSelection || tetherSession.connected) {
        setInspectingStillWhileLive(true);
      }
      if (item.imagePayload) {
        setLoadedImage(item.imagePayload);
        setLocalSourcePath(item.sourcePath);
        setProposals(item.imagePayload.proposals);
        chromaApi.loadLocalImage(item.sourcePath).catch(() => {});
        return;
      }

      // Hydrate restored session snapshot from disk (`sourcePath` or fallback `savedPath`)
      const candidates = [item.sourcePath, item.savedPath].filter(
        (p): p is string => Boolean(p && p.trim())
      );
      for (const pathCandidate of candidates) {
        try {
          const payload = await chromaApi.loadLocalImage(pathCandidate);
          setLoadedImage(payload);
          setLocalSourcePath(pathCandidate);
          setProposals(payload.proposals);
          setLiveFilmstrip((prev) =>
            prev.map((it) =>
              it.shotIndex === item.shotIndex
                ? { ...it, imagePayload: payload }
                : it
            )
          );
          return;
        } catch {
          // Try next candidate path
        }
      }
      showToast(
        `Original file for #${String(item.shotIndex).padStart(
          3,
          "0"
        )} is no longer on disk.`,
        true
      );
    },
    [activeFeedSelection, tetherSession.connected, showToast]
  );

  const handleClearLiveFilmstrip = useCallback(() => {
    setLiveFilmstrip([]);
    setActiveLiveShotIndex(null);
    setInspectingStillWhileLive(false);
    showToast("Cleared Captured Snapshots view (saved files on disk kept)");
  }, [showToast]);

  // Direct USB PTP Camera Tethering handlers
  const handleConnectTetherCamera = async (cam: TetherCameraInfo) => {
    if (!liveOutputDir.trim()) {
      showToast(
        "Select a Save / Output Folder first before connecting your USB camera.",
        true
      );
      return;
    }
    setBusyConnectingTether(true);
    try {
      const st = await chromaApi.connectTetherCamera({
        cameraId: cam.id,
        cameraModel: cam.model,
        vendor: cam.vendor,
        transport: cam.transport,
        outputDir: liveOutputDir.trim(),
        settings: currentLiveDynamicSettings,
      });
      setTetherSession(st);
      setInspectingStillWhileLive(false);
      setSettings((prev) => ({
        ...prev,
        lastLiveOutputDir: liveOutputDir.trim(),
        lastTetherCameraId: cam.id,
        lastCameraLabel: cam.model,
      }));
      showToast(`Connected to ${cam.model} via USB PTP`);
    } catch (err) {
      showToast(String(err), true);
    } finally {
      setBusyConnectingTether(false);
    }
  };

  const handleDisconnectTetherCamera = async () => {
    try {
      await chromaApi.disconnectTetherCamera();
    } catch {
      // ignore
    } finally {
      setTetherSession({
        connected: false,
        cameraId: null,
        cameraModel: null,
        vendor: null,
        outputDir: null,
        liveViewStreaming: false,
        supportsLiveView: false,
        shotsCaptured: 0,
      });
      setInspectingStillWhileLive(false);
      setDetectingFileName(null);
      setLiveManualRotationDeg(0);
      setLiveSceneAnalysis(null);
      setLiveGradeLocked(false);
      showToast("USB camera disconnected");
    }
  };

  const handleTriggerTetherShutter = useCallback(async () => {
    setBusyTriggeringShutter(true);
    try {
      await chromaApi.triggerTetherShutter();
    } catch (err) {
      showToast(String(err), true);
    } finally {
      setBusyTriggeringShutter(false);
    }
  }, [showToast]);

  // Direct Camera Feed handlers
  const handleConnectCameraFeed = async (cfg: LiveFeedSelectionConfig) => {
    setActiveFeedSelection(cfg);
    setInspectingStillWhileLive(false);
    const nextSettings: AppSettings = {
      ...settings,
      lastCameraLabel: cfg.deviceLabel,
      lastCameraResolution: cfg.resolution,
    };
    setSettings(nextSettings);
    chromaApi.updateAppSettings(nextSettings).catch(() => {});
  };

  const handleDisconnectCameraFeed = () => {
    setActiveFeedSelection(null);
    setInspectingStillWhileLive(false);
    setLiveManualRotationDeg(0);
    setLiveSceneAnalysis(null);
    setLiveGradeLocked(false);
    showToast("Camera feed disconnected");
  };

  const activeGradeSpecRef = useRef<GradeSpec>(activeGradeSpec);
  activeGradeSpecRef.current = activeGradeSpec;

  const handleContinuousAnalyzeProbe = useCallback(
    async (probeDataUrl: string, resetSmoothing = false) => {
      try {
        const res = await chromaApi.analyzeLiveFrame(
          probeDataUrl,
          activeGradeSpecRef.current,
          resetSmoothing
        );
        setLiveSceneAnalysis(res);
        setPreviewLut(res.previewLut);
        setProposals(res.proposals);
      } catch {
        // Non-fatal background live analysis tick
      }
    },
    []
  );

  const handleToggleAutoLighting = useCallback(() => {
    setLiveAutoLighting((prev) => {
      const next = !prev;
      if (next) {
        setLiveGradeLocked(false);
      }
      return next;
    });
  }, []);

  const handleToggleGradeLocked = useCallback(() => {
    setLiveGradeLocked((prev) => !prev);
  }, []);

  const handleCaptureLiveSnapshot = useCallback(
    async (
      fullResDataUrl: string,
      printOverride: PrintJobConfig | null = null
    ) => {
      setBusyCapturingSnapshot(true);
      if (printOverride) {
        setBusyQuickPrinting(true);
        showToast(`Sending to ${printOverride.printerName}...`);
      }
      const nextIdx = Math.max(snapshotCounter, liveStatus.shotsCaptured) + 1;
      setSnapshotCounter(nextIdx);
      const fileName = `LiveSnap_${String(nextIdx).padStart(4, "0")}.jpg`;
      const isBoothCapture = boothSequenceActiveRef.current && !printOverride;
      const shouldAutoSave =
        !isBoothCapture &&
        (liveBehavior === "auto_grade_and_save" || Boolean(printOverride)) &&
        Boolean(liveOutputDir.trim());

      try {
        const res = await chromaApi.processCameraSnapshot({
          bytesBase64: fullResDataUrl,
          fileName,
          outputDir: liveOutputDir.trim() || null,
          autoSave: shouldAutoSave,
          shotIndex: nextIdx,
          settings: isBoothCapture
            ? {
                ...currentLiveDynamicSettings,
                autoPrint: false,
                suppressIndividualAutoPrint: true,
              }
            : currentLiveDynamicSettings,
          printOverride,
        });

        if (isBoothCapture) {
          ingestCapturedBoothPose(res.sourcePath, res.thumbDataUrl);
          return;
        }

        setLoadedImage(res.imagePayload);
        setLocalSourcePath(res.sourcePath);
        setProposals(res.imagePayload.proposals);
        setActiveLiveShotIndex(res.shotIndex);

        const filmItem: LiveFilmstripItem = {
          shotIndex: res.shotIndex,
          sourcePath: res.sourcePath,
          fileName,
          isRaw: false,
          thumbDataUrl: res.thumbDataUrl,
          imagePayload: res.imagePayload,
          status: res.savedPath ? "saved" : "pending",
          savedPath: res.savedPath,
          cleanPath: res.cleanPath,
          printed: res.printed,
        };
        setLiveFilmstrip((prev) => [filmItem, ...prev].slice(0, 60));

        if (printOverride) {
          setSettings((prev) => ({
            ...prev,
            lastPrinterName: printOverride.printerName,
            lastPaperSize: printOverride.paperSize,
          }));
        }

        if (res.printError) {
          showToast(`Print failed: ${res.printError}`, true);
        } else if (res.printed) {
          showToast(
            `Queued #${String(res.shotIndex).padStart(3, "0")} for printing`
          );
        } else if (res.savedPath) {
          showToast(
            `Captured & saved #${String(res.shotIndex).padStart(3, "0")} to Output Folder`
          );
        } else {
          setInspectingStillWhileLive(true);
          showToast(
            liveOutputDir.trim()
              ? `Captured #${String(res.shotIndex).padStart(3, "0")} — tweak sliders & click Save Shot`
              : `Captured #${String(res.shotIndex).padStart(3, "0")} — click Save Photo or Print`
          );
        }
      } catch (err) {
        showToast(String(err), true);
      } finally {
        setBusyCapturingSnapshot(false);
        if (printOverride) {
          setBusyQuickPrinting(false);
        }
      }
    },
    [
      snapshotCounter,
      liveStatus.shotsCaptured,
      liveBehavior,
      liveOutputDir,
      currentLiveDynamicSettings,
      ingestCapturedBoothPose,
      showToast,
    ]
  );

  const hasAnyActiveOverlay = Boolean(
    (overlayConfig.enableFrame &&
      (overlayConfig.landscapeFramePath || overlayConfig.portraitFramePath)) ||
      (overlayConfig.enableLogo && overlayConfig.logoPath) ||
      (overlayConfig.enableQr && effectivePreviewQrTemplate.trim())
  );

  const gdriveJobsBySource = useMemo(() => {
    const map: Record<string, GDriveUploadJob> = {};
    const jobs = deliveryStatus?.gdrive.jobs ?? [];
    // Iterate reverse so newest job for a given sourceKey wins
    for (let i = jobs.length - 1; i >= 0; i--) {
      const j = jobs[i];
      if (j.sourceKey) map[j.sourceKey] = j;
      if (j.filePath) map[j.filePath] = j;
    }
    return map;
  }, [deliveryStatus?.gdrive.jobs]);

  const gdriveCounts = deliveryStatus?.gdrive.counts ?? {
    uploading: 0,
    uploaded: 0,
    queuedOffline: 0,
    failed: 0,
  };
  const gdrivePendingCount =
    gdriveCounts.failed + gdriveCounts.queuedOffline;

  const handleToggleLiveWallWindow = useCallback(async () => {
    try {
      const currentlyOpen = await chromaApi.isLiveWallWindowOpen();
      if (currentlyOpen) {
        await chromaApi.closeLiveWallWindow();
        setLiveWallOpen(false);
        showToast("Closed Guest Live Wall window");
      } else {
        await chromaApi.openLiveWallWindow();
        setLiveWallOpen(true);
        showToast(
          "Launched Guest Live Wall — drag to TV/projector & press F11 for fullscreen"
        );
      }
    } catch (err) {
      showToast(String(err), true);
    }
  }, [showToast]);

  const handleRetrySingleGDriveUpload = useCallback(
    async (jobOrSourceKey: string) => {
      try {
        await chromaApi.retryGDriveUpload(jobOrSourceKey);
        showToast("Queued Google Drive upload retry");
      } catch (err) {
        showToast(String(err), true);
      }
    },
    [showToast]
  );

  const handleRetryAllGDriveUploads = useCallback(async () => {
    try {
      const count = await chromaApi.retryAllGDriveUploads();
      showToast(`Retrying ${count} pending Google Drive upload(s)`);
    } catch (err) {
      showToast(String(err), true);
    }
  }, [showToast]);

  // Silent one-click direct print for an existing Live Cam shot
  const handleDirectPrintLiveShot = useCallback(
    async (item: LiveFilmstripItem, job: PrintJobConfig) => {
      const hasPool =
        printQueueSnapshot.poolConfig.loadBalanceEnabled &&
        printQueueSnapshot.poolConfig.enabledPrinters.length > 0;
      if (!job.printerName.trim() && !hasPool) {
        showToast("Select a printer in Quick Print settings first.", true);
        return;
      }
      setBusyQuickPrinting(true);
      showToast(
        `Queuing print${job.printerName.trim() ? ` to ${job.printerName}` : ""}...`
      );
      try {
        let renderedPath = item.savedPath;
        if (!renderedPath && liveOutputDir.trim()) {
          const savedRes = await chromaApi.saveLivePhoto(
            item.sourcePath,
            liveOutputDir.trim(),
            item.shotIndex,
            { ...currentLiveDynamicSettings, autoPrint: false }
          );
          renderedPath = savedRes.savedPath;
          setLiveFilmstrip((prev) =>
            prev.map((it) =>
              it.shotIndex === item.shotIndex
                ? {
                    ...it,
                    status: "saved",
                    savedPath: savedRes.savedPath,
                    cleanPath: savedRes.cleanPath,
                  }
                : it
            )
          );
        }

        const itemCrop = cropByPhotoKey[item.sourcePath];
        const rep = await chromaApi.printImage({
          alreadyRenderedPath: item.sourcePath ? null : renderedPath,
          sourcePath: item.sourcePath,
          grade: activeGradeSpec,
          fineTune,
          overlay: hasAnyActiveOverlay ? overlayConfig : null,
          crop: isIdentityCrop(itemCrop) ? null : itemCrop,
          printJob: job,
          shotIndex: item.shotIndex,
        });

        setLiveFilmstrip((prev) =>
          prev.map((it) =>
            it.shotIndex === item.shotIndex ? { ...it, printed: true } : it
          )
        );
        setSettings((prev) => ({
          ...prev,
          lastPrinterName: job.printerName || prev.lastPrinterName,
          lastPaperSize: job.paperSize,
        }));
        if (rep.warning) {
          showToast(rep.warning, true);
        } else {
          showToast(
            `Queued on ${rep.printerName}${
              rep.borderlessApplied ? " (Borderless)" : ""
            }`
          );
        }
      } catch (err) {
        showToast(String(err), true);
      } finally {
        setBusyQuickPrinting(false);
      }
    },
    [
      printQueueSnapshot.poolConfig,
      liveOutputDir,
      currentLiveDynamicSettings,
      cropByPhotoKey,
      activeGradeSpec,
      fineTune,
      hasAnyActiveOverlay,
      overlayConfig,
      showToast,
    ]
  );

  // One-click USB PTP Tether Live Cam print handler
  const handleDirectPrintFromTetherLiveCam = useCallback(
    async (
      job: PrintJobConfig,
      forceNewCapture: boolean,
      fallbackEvfGetter: () => string | null
    ) => {
      if (!job.printerName.trim()) {
        showToast("Select a printer in Quick Print settings first.", true);
        return;
      }
      const latest = liveFilmstrip[0] ?? null;
      if (!forceNewCapture && latest) {
        await handleDirectPrintLiveShot(latest, job);
        return;
      }

      pendingTetherPrintJobRef.current = job;
      setBusyTriggeringShutter(true);
      showToast(`Capturing & sending to ${job.printerName}...`);
      try {
        await chromaApi.triggerTetherShutter();
      } catch (err) {
        pendingTetherPrintJobRef.current = null;
        const evfUrl = fallbackEvfGetter();
        if (evfUrl) {
          await handleCaptureLiveSnapshot(evfUrl, job);
        } else {
          showToast(String(err), true);
        }
      } finally {
        setBusyTriggeringShutter(false);
      }
    },
    [
      liveFilmstrip,
      handleDirectPrintLiveShot,
      handleCaptureLiveSnapshot,
      showToast,
    ]
  );

  const handleUpdateQuickPrintJob = useCallback((next: PrintJobConfig) => {
    setLiveAutoPrintJob(next);
  }, []);

  const captureAppDisplaySnapshot = useCallback((): string | null => {
    try {
      const canvases = Array.from(document.querySelectorAll("canvas"));
      const activeCanvas = canvases.find(
        (c) => c.width > 64 && c.height > 64 && c.offsetParent !== null
      );
      if (activeCanvas) {
        return activeCanvas.toDataURL("image/jpeg", 0.93);
      }
    } catch {
      // Fallback to proxy data URL
    }
    return loadedImage?.proxyDataUrl ?? null;
  }, [loadedImage?.proxyDataUrl]);

  const openInAppPreviewModal = useCallback(
    (payload: PrintPreviewPayload, job: PrintJobConfig) => {
      setInAppPrintPreview({
        payload,
        printJob: job,
        cacheNonce: Date.now(),
        appDisplayDataUrl: captureAppDisplaySnapshot(),
      });
    },
    [captureAppDisplaySnapshot]
  );

  const handleOpenLastPrintPreview = useCallback(
    async (job: PrintJobConfig) => {
      try {
        const payload = await chromaApi.getLastPrintPreview(job);
        openInAppPreviewModal(payload, job);
      } catch (err) {
        showToast(String(err), true);
      }
    },
    [openInAppPreviewModal, showToast]
  );

  const handlePreviewLivePrintFile = useCallback(
    async (
      job: PrintJobConfig,
      latestShot: LiveFilmstripItem | null,
      liveFrameGetter: () => string | null
    ) => {
      try {
        if (latestShot) {
          const shotCrop = cropByPhotoKey[latestShot.sourcePath];
          const payload = await chromaApi.generatePrintPreview({
            alreadyRenderedPath: null,
            sourcePath: latestShot.sourcePath,
            grade: activeGradeSpec,
            fineTune,
            overlay: hasAnyActiveOverlay ? overlayConfig : null,
            crop: isIdentityCrop(shotCrop) ? null : shotCrop,
            printJob: job,
            shotIndex: latestShot.shotIndex,
          });
          openInAppPreviewModal(payload, job);
          return;
        }
        const frameUrl = liveFrameGetter();
        if (frameUrl) {
          await chromaApi.loadClipboardImage(frameUrl, "Live_Print_Preview.jpg");
        }
        const payload = await chromaApi.generatePrintPreview({
          alreadyRenderedPath: null,
          sourcePath: null,
          grade: activeGradeSpec,
          fineTune,
          overlay: hasAnyActiveOverlay ? overlayConfig : null,
          printJob: job,
          shotIndex: 1,
        });
        openInAppPreviewModal(payload, job);
      } catch (err) {
        showToast(String(err), true);
      }
    },
    [
      cropByPhotoKey,
      activeGradeSpec,
      fineTune,
      hasAnyActiveOverlay,
      overlayConfig,
      openInAppPreviewModal,
      showToast,
    ]
  );

  const handleRotateLiveStep = useCallback((deltaDeg: number) => {
    setLiveManualRotationDeg((d) => (((d + deltaDeg) % 360) + 360) % 360);
  }, []);

  const handleResetManualRotation = useCallback(() => {
    setLiveManualRotationDeg(0);
  }, []);

  const handleSaveLivePendingShot = async (item: LiveFilmstripItem) => {
    if (!liveOutputDir.trim()) {
      showToast("Select a Save / Output Folder in Live Capture first.", true);
      return;
    }
    setBusySavingLiveShot(true);
    try {
      const res = await chromaApi.saveLivePhoto(
        item.sourcePath,
        liveOutputDir,
        item.shotIndex,
        currentLiveDynamicSettings
      );
      setLiveFilmstrip((prev) =>
        prev.map((it) =>
          it.shotIndex === item.shotIndex
            ? {
                ...it,
                status: "saved",
                savedPath: res.savedPath,
                cleanPath: res.cleanPath,
                printed: res.printed || it.printed,
              }
            : it
        )
      );
      showToast(
        res.printed
          ? `Saved & printed #${String(item.shotIndex).padStart(3, "0")}`
          : `Saved #${String(item.shotIndex).padStart(3, "0")} to Output Folder`
      );
    } catch (err) {
      showToast(String(err), true);
    } finally {
      setBusySavingLiveShot(false);
    }
  };

  // Direct Print handlers
  const handleOpenToolbarPrint = useCallback(() => {
    if (!loadedImage) return;
    setPrintModalTarget({
      open: true,
      label: loadedImage.sourceLabel,
      alreadyRenderedPath: null,
      sourcePath: localSourcePath,
      shotIndex: activeLiveShotIndex ?? 1,
    });
  }, [loadedImage, localSourcePath, activeLiveShotIndex]);

  const handleQuickPrintLiveShot = (item: LiveFilmstripItem) => {
    setPrintModalTarget({
      open: true,
      label: `#${String(item.shotIndex).padStart(3, "0")} ${item.fileName}`,
      alreadyRenderedPath: item.sourcePath ? null : item.savedPath,
      sourcePath: item.sourcePath,
      shotIndex: item.shotIndex,
    });
  };

  const handleExecutePrint = async (
    job: PrintJobConfig,
    includeOverlays: boolean
  ) => {
    showToast(`Printing to ${job.printerName}...`);
    try {
      const targetCrop = printModalTarget.sourcePath
        ? cropByPhotoKey[printModalTarget.sourcePath]
        : activeCrop;
      const rep = await chromaApi.printImage({
        alreadyRenderedPath: printModalTarget.alreadyRenderedPath,
        sourcePath: printModalTarget.sourcePath,
        grade: activeGradeSpec,
        fineTune,
        overlay: includeOverlays ? overlayConfig : null,
        crop: isIdentityCrop(targetCrop) ? null : targetCrop,
        printJob: job,
        shotIndex: printModalTarget.shotIndex,
      });
      setSettings((prev) => ({
        ...prev,
        lastPrinterName: job.printerName || prev.lastPrinterName,
        lastPaperSize: job.paperSize,
      }));
      setLiveAutoPrintJob((prev) =>
        prev.printerName === job.printerName || !prev.printerName
          ? {
              ...prev,
              printerName: job.printerName || prev.printerName,
              paperSize: job.paperSize,
              mediaType: job.mediaType ?? prev.mediaType,
            }
          : prev
      );
      if (rep.warning) {
        showToast(rep.warning, true);
      } else {
        showToast(
          `Queued on ${rep.printerName}${
            rep.borderlessApplied ? " (Borderless)" : ""
          }`
        );
      }
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const handleExecutePreviewPrintFile = async (
    job: PrintJobConfig,
    includeOverlays: boolean
  ) => {
    try {
      const targetCrop = printModalTarget.sourcePath
        ? cropByPhotoKey[printModalTarget.sourcePath]
        : activeCrop;
      const payload = await chromaApi.generatePrintPreview({
        alreadyRenderedPath: printModalTarget.alreadyRenderedPath,
        sourcePath: printModalTarget.sourcePath,
        grade: activeGradeSpec,
        fineTune,
        overlay: includeOverlays ? overlayConfig : null,
        crop: isIdentityCrop(targetCrop) ? null : targetCrop,
        printJob: job,
        shotIndex: printModalTarget.shotIndex,
      });
      openInAppPreviewModal(payload, job);
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const handlePrintExistingPreviewFile = useCallback(
    async (
      filePath: string,
      job: PrintJobConfig
    ): Promise<PrintExecutionReport | null> => {
      showToast(`Sending previewed print file to ${job.printerName}...`);
      try {
        const rep = await chromaApi.printExistingPreviewFile(filePath, job);
        setSettings((prev) => ({
          ...prev,
          lastPrinterName: job.printerName || prev.lastPrinterName,
          lastPaperSize: job.paperSize,
        }));
        if (rep.warning) {
          showToast(rep.warning, true);
        } else {
          showToast(
            `Queued on ${rep.printerName}${
              rep.borderlessApplied ? " (Borderless)" : ""
            }`
          );
        }
        return rep;
      } catch (err) {
        showToast(String(err), true);
        return null;
      }
    },
    [showToast]
  );

  const handleExportCube = async () => {
    const defaultName = previewLut?.gradeTitle ?? "ChromaBridge_Grade";
    const dest = await chromaApi.pickSaveCubePath(defaultName);
    if (!dest) return;
    try {
      await chromaApi.exportCubeLut(activeGradeSpec, fineTune, dest);
      showToast("Exported 33×33×33 .cube 3D LUT");
    } catch (err) {
      showToast(String(err), true);
    }
  };

  const handleSaveStandaloneImage = async () => {
    if (!loadedImage) return;
    const dest = await chromaApi.pickSaveImagePath(loadedImage.sourceLabel);
    if (!dest) return;
    setBusyApplying(true);
    try {
      await chromaApi.exportStandaloneGradedImage(
        localSourcePath,
        dest,
        activeGradeSpec,
        fineTune,
        overlayConfig,
        isIdentityCrop(activeCrop) ? null : activeCrop
      );
      showToast("Saved full-resolution graded photo");
    } catch (err) {
      showToast(String(err), true);
    } finally {
      setBusyApplying(false);
    }
  };

  const selectedPendingLiveShot = useMemo(
    () =>
      liveFilmstrip.find((it) => it.shotIndex === activeLiveShotIndex) ?? null,
    [liveFilmstrip, activeLiveShotIndex]
  );

  const liveStreamActive =
    liveStatus.running ||
    tetherSession.connected ||
    Boolean(activeFeedSelection);

  const isViewingLiveStream =
    (tetherSession.connected || Boolean(activeFeedSelection)) &&
    !inspectingStillWhileLive;

  const activeDiagnostics =
    (isViewingLiveStream ? liveSceneAnalysis?.diagnostics : null) ??
    loadedImage?.diagnostics ??
    liveSceneAnalysis?.diagnostics ??
    null;

  // Step through visible (cull-filtered) filmstrip items via Left/Right arrow keys
  const handleStepFilmstrip = useCallback(
    (delta: -1 | 1) => {
      const useLive =
        activeLiveShotIndex !== null ||
        (liveFilmstrip.length > 0 && folderItems.length === 0);
      if (useLive) {
        const visibleLive = liveFilmstrip.filter((shot) =>
          passesCullFilter(photoCullMap[shot.sourcePath], cullFilter)
        );
        if (visibleLive.length === 0) return;
        const curIdx = visibleLive.findIndex(
          (s) => s.shotIndex === activeLiveShotIndex
        );
        const nextIdx =
          curIdx < 0
            ? 0
            : Math.min(visibleLive.length - 1, Math.max(0, curIdx + delta));
        const target = visibleLive[nextIdx];
        if (target) {
          void handleSelectLiveShot(target);
        }
        return;
      }

      const visibleFolder = folderItems.filter((it) =>
        passesCullFilter(photoCullMap[it.path], cullFilter)
      );
      if (visibleFolder.length === 0) return;
      const curIdx = visibleFolder.findIndex(
        (it) => it.path === localSourcePath
      );
      const nextIdx =
        curIdx < 0
          ? 0
          : Math.min(visibleFolder.length - 1, Math.max(0, curIdx + delta));
      const target = visibleFolder[nextIdx];
      if (target) {
        void handleLoadLocalPath(target.path);
      }
    },
    [
      activeLiveShotIndex,
      liveFilmstrip,
      folderItems,
      photoCullMap,
      cullFilter,
      localSourcePath,
      handleSelectLiveShot,
      handleLoadLocalPath,
    ]
  );

  // Global Workstation Keyboard Shortcuts (paused while typing inside text inputs or form modals)
  useEffect(() => {
    const isEditable = (el: EventTarget | null): boolean => {
      if (!(el instanceof HTMLElement)) return false;
      const tag = el.tagName;
      if (tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable) {
        return true;
      }
      if (tag === "INPUT") {
        const inputType = (el as HTMLInputElement).type;
        return inputType !== "range" && inputType !== "checkbox";
      }
      return false;
    };

    const hasBlockingFormModal =
      showNewEventModal ||
      showEventQrCardModal ||
      showSettings ||
      printModalTarget.open ||
      Boolean(inAppPrintPreview);

    const onKeyDown = (e: KeyboardEvent) => {
      if (isEditable(e.target) || hasBlockingFormModal) return;

      if (e.key === "?") {
        e.preventDefault();
        setShowShortcutsModal((o) => !o);
        return;
      }
      if (showShortcutsModal) return;

      if (e.code === "Backslash" || e.key === "\\") {
        e.preventDefault();
        setKeyHoldBefore(true);
        return;
      }

      if (e.ctrlKey || e.metaKey || e.altKey) return;

      if (e.code === "Space" && !e.repeat) {
        if (
          boothModeEnabled &&
          !boothSequenceActive &&
          (tetherSession.connected ||
            Boolean(activeFeedSelection) ||
            liveStatus.running)
        ) {
          e.preventDefault();
          handleStartBoothSequence();
          return;
        }
        if (tetherSession.connected) {
          e.preventDefault();
          void handleTriggerTetherShutter();
        } else if (activeFeedSelection) {
          e.preventDefault();
          window.dispatchEvent(new CustomEvent("cb-trigger-snapshot"));
        }
        return;
      }

      if ((e.key === "p" || e.key === "P") && !e.repeat) {
        if (loadedImage) {
          e.preventDefault();
          handleOpenToolbarPrint();
        }
        return;
      }

      if ((e.key === "r" || e.key === "R") && !e.repeat) {
        if (isViewingLiveStream) {
          e.preventDefault();
          handleRotateLiveStep(90);
        } else if (loadedImage) {
          e.preventDefault();
          handleRotateActiveStill90Cw();
        }
        return;
      }

      if (
        (e.key === "1" ||
          e.key === "2" ||
          e.key === "3" ||
          e.key === "4" ||
          e.key === "5") &&
        !e.repeat
      ) {
        if (activePhotoKey) {
          e.preventDefault();
          handleSetPhotoRating(activePhotoKey, Number(e.key), true);
        }
        return;
      }

      if ((e.key === "x" || e.key === "X") && !e.repeat) {
        if (activePhotoKey) {
          e.preventDefault();
          handleTogglePhotoRejected(activePhotoKey);
        }
        return;
      }

      if (e.key === "ArrowLeft") {
        e.preventDefault();
        handleStepFilmstrip(-1);
        return;
      }
      if (e.key === "ArrowRight") {
        e.preventDefault();
        handleStepFilmstrip(1);
        return;
      }

      if (
        (e.key === "+" || e.key === "=" || e.code === "NumpadAdd") &&
        loadedImage &&
        !isViewingLiveStream
      ) {
        e.preventDefault();
        setZoomCommand((z) => ({ seq: (z?.seq ?? 0) + 1, action: "in" }));
        return;
      }
      if (
        (e.key === "-" || e.key === "_" || e.code === "NumpadSubtract") &&
        loadedImage &&
        !isViewingLiveStream
      ) {
        e.preventDefault();
        setZoomCommand((z) => ({ seq: (z?.seq ?? 0) + 1, action: "out" }));
        return;
      }
      if (
        (e.key === "0" || e.code === "Numpad0") &&
        loadedImage &&
        !isViewingLiveStream
      ) {
        e.preventDefault();
        setZoomCommand((z) => ({ seq: (z?.seq ?? 0) + 1, action: "reset" }));
      }
    };

    const onKeyUp = (e: KeyboardEvent) => {
      if (e.code === "Backslash" || e.key === "\\") {
        setKeyHoldBefore(false);
      }
    };

    const onBlur = () => setKeyHoldBefore(false);

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, [
    showNewEventModal,
    showEventQrCardModal,
    showSettings,
    printModalTarget.open,
    inAppPrintPreview,
    showShortcutsModal,
    boothModeEnabled,
    boothSequenceActive,
    liveStatus.running,
    handleStartBoothSequence,
    tetherSession.connected,
    activeFeedSelection,
    loadedImage,
    isViewingLiveStream,
    activePhotoKey,
    handleTriggerTetherShutter,
    handleOpenToolbarPrint,
    handleRotateLiveStep,
    handleRotateActiveStill90Cw,
    handleSetPhotoRating,
    handleTogglePhotoRejected,
    handleStepFilmstrip,
  ]);

  return (
    <div className="flex flex-col h-screen w-screen bg-[#1b1b1b] text-[#ebebeb] overflow-hidden">
      {/* Zone 1: Top Workstation Bar */}
      <TopToolbar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        liveStreamActive={liveStreamActive}
        canPrint={Boolean(loadedImage)}
        sessions={eventSessions}
        activeSession={activeEventSession}
        onSelectSession={(id) => void handleSwitchEventSession(id)}
        onOpenNewSessionModal={() => setShowNewEventModal(true)}
        onDeleteSession={(id) => void handleDeleteEventSession(id)}
        onOpenPhoto={() => void handleOpenLocalFile()}
        onOpenFolder={() => void handleOpenFolder()}
        onOpenPrint={handleOpenToolbarPrint}
        printQueueOpen={printQueueOpen}
        printQueueCounts={printQueueSnapshot.counts}
        onTogglePrintQueue={() => {
          setGuestDeliveryOpen(false);
          setPrintQueueOpen((o) => !o);
        }}
        guestDeliveryOpen={guestDeliveryOpen}
        wifiRunning={Boolean(deliveryStatus?.wifi.running)}
        gdriveConnected={Boolean(deliveryStatus?.gdrive.connected)}
        gdriveEmail={deliveryStatus?.gdrive.email ?? ""}
        gdriveAutoUpload={Boolean(deliveryStatus?.config.gdriveAutoUpload)}
        gdriveCounts={gdriveCounts}
        onToggleGuestDelivery={() => {
          setPrintQueueOpen(false);
          setGuestDeliveryOpen((o) => !o);
        }}
        liveWallOpen={liveWallOpen}
        onToggleLiveWall={() => void handleToggleLiveWallWindow()}
        onOpenShortcuts={() => setShowShortcutsModal(true)}
        onOpenSettings={() => setShowSettings(true)}
      />

      {/* Zone 2 (Center Stage) + Zone 3 (Right Inspector) */}
      <div className="flex-1 min-h-0 flex flex-row overflow-hidden">
        {/* Zone 2: Center Stage (Main Viewport + Collapsible Bottom Filmstrip) */}
        <div className="relative flex-1 min-w-0 min-h-0 flex flex-col overflow-hidden">
          <PhotoBoothOverlayHud
            active={boothSequenceActive}
            layout={boothLayout}
            requiredPoses={requiredBoothPoses}
            capturedPoses={boothCapturedPoses}
            secondsLeft={boothSecondsLeft}
            flashActive={boothFlashActive}
            assembling={boothAssembling}
            onAbort={handleAbortBoothSequence}
          />
          {tetherSession.connected && !inspectingStillWhileLive ? (
            <TetherLiveView
              session={tetherSession}
              previewLut={previewLut}
              fineTune={fineTune}
              overlayConfig={overlayConfig}
              overlayAssets={overlayAssets}
              liveFilmstrip={liveFilmstrip}
              activeLiveShotIndex={activeLiveShotIndex}
              transferringFileName={detectingFileName}
              busyShutter={busyTriggeringShutter}
              busyQuickPrinting={busyQuickPrinting}
              quickPrintJob={liveAutoPrintJob}
              onChangeQuickPrintJob={handleUpdateQuickPrintJob}
              onPreviewLivePrintFile={handlePreviewLivePrintFile}
              onOpenLastPrintPreview={(job) =>
                void handleOpenLastPrintPreview(job)
              }
              onStatusToast={showToast}
              liveSceneAnalysis={liveSceneAnalysis}
              autoLightingEnabled={liveAutoLighting}
              gradeLocked={liveGradeLocked}
              onToggleAutoLighting={handleToggleAutoLighting}
              onToggleGradeLocked={handleToggleGradeLocked}
              onContinuousAnalyzeProbe={handleContinuousAnalyzeProbe}
              autoRotate={liveAutoRotate}
              manualRotationDeg={liveManualRotationDeg}
              onToggleAutoRotate={() => setLiveAutoRotate((v) => !v)}
              onRotateStep={handleRotateLiveStep}
              onResetManualRotation={handleResetManualRotation}
              isWideLayout={true}
              stackedHeight={480}
              isExpanded={false}
              onResizeStackedHeight={() => {}}
              onToggleExpand={() => {}}
              onDisconnect={handleDisconnectTetherCamera}
              onTriggerShutter={handleTriggerTetherShutter}
              onDirectPrintFromLiveCam={handleDirectPrintFromTetherLiveCam}
              onSelectLiveShot={handleSelectLiveShot}
              onSaveLiveShot={handleSaveLivePendingShot}
              onQuickPrintLiveShot={handleQuickPrintLiveShot}
              onClearLiveFilmstrip={handleClearLiveFilmstrip}
              filmstripCollapsed={filmstripCollapsed}
              onToggleFilmstripCollapsed={() =>
                setFilmstripCollapsed((c) => !c)
              }
              externalHoldBefore={keyHoldBefore}
            />
          ) : activeFeedSelection && !inspectingStillWhileLive ? (
            <CameraFeedView
              selection={activeFeedSelection}
              previewLut={previewLut}
              fineTune={fineTune}
              overlayConfig={overlayConfig}
              overlayAssets={overlayAssets}
              liveFilmstrip={liveFilmstrip}
              activeLiveShotIndex={activeLiveShotIndex}
              busyCapturing={busyCapturingSnapshot}
              busyQuickPrinting={busyQuickPrinting}
              quickPrintJob={liveAutoPrintJob}
              onChangeQuickPrintJob={handleUpdateQuickPrintJob}
              onPreviewLivePrintFile={handlePreviewLivePrintFile}
              onOpenLastPrintPreview={(job) =>
                void handleOpenLastPrintPreview(job)
              }
              onStatusToast={showToast}
              liveSceneAnalysis={liveSceneAnalysis}
              autoLightingEnabled={liveAutoLighting}
              gradeLocked={liveGradeLocked}
              onToggleAutoLighting={handleToggleAutoLighting}
              onToggleGradeLocked={handleToggleGradeLocked}
              onContinuousAnalyzeProbe={handleContinuousAnalyzeProbe}
              autoRotate={liveAutoRotate}
              manualRotationDeg={liveManualRotationDeg}
              onToggleAutoRotate={() => setLiveAutoRotate((v) => !v)}
              onRotateStep={handleRotateLiveStep}
              onResetManualRotation={handleResetManualRotation}
              isWideLayout={true}
              stackedHeight={480}
              isExpanded={false}
              onResizeStackedHeight={() => {}}
              onToggleExpand={() => {}}
              onDisconnect={handleDisconnectCameraFeed}
              onCaptureSnapshot={handleCaptureLiveSnapshot}
              onDirectPrintLatestShot={handleDirectPrintLiveShot}
              onSelectLiveShot={handleSelectLiveShot}
              onSaveLiveShot={handleSaveLivePendingShot}
              onQuickPrintLiveShot={handleQuickPrintLiveShot}
              onClearLiveFilmstrip={handleClearLiveFilmstrip}
              filmstripCollapsed={filmstripCollapsed}
              onToggleFilmstripCollapsed={() =>
                setFilmstripCollapsed((c) => !c)
              }
              externalHoldBefore={keyHoldBefore}
            />
          ) : (
            <LutPreviewCanvas
              loadedImage={loadedImage}
              activeSourcePath={localSourcePath}
              previewLut={previewLut}
              fineTune={fineTune}
              crop={activeCrop}
              onChangeCrop={handleChangeActiveCrop}
              externalHoldBefore={keyHoldBefore}
              zoomCommand={zoomCommand}
              overlayConfig={overlayConfig}
              overlayAssets={overlayAssets}
              liveFilmstrip={liveFilmstrip}
              liveActive={liveStreamActive}
              activeLiveShotIndex={activeLiveShotIndex}
              folderName={
                openedFolderDir ? folderBaseName(openedFolderDir) : null
              }
              folderItems={folderItems}
              folderThumbs={folderThumbs}
              photoCullMap={photoCullMap}
              cullFilter={cullFilter}
              onChangeCullFilter={setCullFilter}
              onSetPhotoRating={(key, r) => handleSetPhotoRating(key, r, false)}
              onTogglePhotoRejected={handleTogglePhotoRejected}
              filmstripCollapsed={filmstripCollapsed}
              onToggleFilmstripCollapsed={() =>
                setFilmstripCollapsed((c) => !c)
              }
              onSelectFolderItem={(p) => void handleLoadLocalPath(p)}
              onClearFolder={() => {
                setOpenedFolderDir(null);
                setFolderItems([]);
                setFolderThumbs({});
              }}
              onOpenFolder={() => void handleOpenFolder()}
              isDragHovering={isDragHovering}
              quickPrintJob={liveAutoPrintJob}
              busyQuickPrinting={busyQuickPrinting}
              onChangeQuickPrintJob={handleUpdateQuickPrintJob}
              onStatusToast={showToast}
              onOpenLastPrintPreview={(job) =>
                void handleOpenLastPrintPreview(job)
              }
              onPreviewPrintActiveLiveShot={(job) => {
                const target =
                  selectedPendingLiveShot ?? liveFilmstrip[0] ?? null;
                const srcKey = target?.sourcePath ?? localSourcePath ?? "";
                const c = srcKey ? cropByPhotoKey[srcKey] : activeCrop;
                chromaApi
                  .generatePrintPreview({
                    alreadyRenderedPath: null,
                    sourcePath: target?.sourcePath ?? localSourcePath,
                    grade: activeGradeSpec,
                    fineTune,
                    overlay: hasAnyActiveOverlay ? overlayConfig : null,
                    crop: isIdentityCrop(c) ? null : c,
                    printJob: job,
                    shotIndex: target?.shotIndex ?? activeLiveShotIndex ?? 1,
                  })
                  .then((payload) => openInAppPreviewModal(payload, job))
                  .catch((err) => showToast(String(err), true));
              }}
              onDirectPrintActiveLiveShot={(job) => {
                const target =
                  selectedPendingLiveShot ?? liveFilmstrip[0] ?? null;
                if (target) {
                  void handleDirectPrintLiveShot(target, job);
                } else {
                  void handleExecutePrint(job, hasAnyActiveOverlay);
                }
              }}
              onBrowseImage={() => void handleOpenLocalFile()}
              onLoadSampleChart={handleLoadSampleChart}
              onSelectLiveShot={handleSelectLiveShot}
              onSaveLiveShot={handleSaveLivePendingShot}
              onQuickPrintLiveShot={handleQuickPrintLiveShot}
              onClearLiveFilmstrip={handleClearLiveFilmstrip}
              gdriveJobsBySource={gdriveJobsBySource}
              gdrivePendingCount={gdrivePendingCount}
              onRetryGDriveUpload={(key) =>
                void handleRetrySingleGDriveUpload(key)
              }
              onRetryAllGDriveUploads={() =>
                void handleRetryAllGDriveUploads()
              }
              onReturnToLiveView={
                (tetherSession.connected || Boolean(activeFeedSelection)) &&
                inspectingStillWhileLive
                  ? () => setInspectingStillWhileLive(false)
                  : undefined
              }
            />
          )}

          {/* Unified Floating Bottom-Right Toast Stack */}
          {toasts.length > 0 && (
            <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-[380px] pointer-events-none">
              {toasts.map((t) => (
                <div
                  key={t.id}
                  className={`cb-toast-enter pointer-events-auto px-3.5 py-2.5 rounded-lg border shadow-[0_12px_32px_rgba(0,0,0,0.65)] flex items-start gap-2.5 text-[11.5px] leading-snug ${
                    t.isError
                      ? "bg-[#2e171a] border-[#783037] text-[#ffc4c9]"
                      : "bg-[#1a2533] border-[#31557d] text-[#d6e9ff]"
                  }`}
                >
                  {t.isError ? (
                    <AlertTriangle className="w-4 h-4 text-[#ff8b94] shrink-0 mt-0.5" />
                  ) : (
                    <CheckCircle2 className="w-4 h-4 text-[#75b8ff] shrink-0 mt-0.5" />
                  )}
                  <span className="flex-1 break-words">{t.text}</span>
                  <button
                    type="button"
                    onClick={() => dismissToast(t.id)}
                    aria-label="Dismiss notification"
                    className="p-0.5 rounded hover:bg-white/10 text-current opacity-70 hover:opacity-100 cursor-pointer shrink-0"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Zone 3: Right Inspector (360px wide) */}
        <aside className="w-[360px] shrink-0 border-l border-[#333333] bg-[#1b1b1b] flex flex-col min-h-0 overflow-hidden">
          <DiagnosticsStrip diagnostics={activeDiagnostics} />

          {/* Scrollable Active Mode Controls */}
          <main className="flex-1 min-h-0 overflow-y-auto bg-[#1b1b1b]">
            {activeTab === "edit" && (
              <AdaptiveTab
                proposals={proposals}
                selectedStyle={adaptiveStyle}
                activeGradeMode={editGradeMode}
                selectedCustomLutId={selectedCustomLutId}
                customLuts={customLuts}
                customPresets={customPresets}
                activePresetId={activeCustomPresetId}
                skinProtection={adaptiveSkinProt}
                aiRefinement={aiRefinement}
                busyAi={busyAi}
                hasImage={Boolean(loadedImage || liveSceneAnalysis)}
                hasApiKey={Boolean(settings.geminiApiKey.trim())}
                onSelectStyle={(style, recSkin, recSharpness) => {
                  setEditGradeMode("adaptive");
                  setAdaptiveStyle(style);
                  setActiveCustomPresetId(null);
                  if (typeof recSkin === "number") {
                    setAdaptiveSkinProt(recSkin);
                  }
                  if (typeof recSharpness === "number") {
                    setFineTune((prev) => ({
                      ...prev,
                      sharpness: recSharpness,
                    }));
                  }
                }}
                onSelectCustomLut={(lutId) => {
                  setSelectedCustomLutId(lutId);
                  setEditGradeMode("custom_lut");
                  setActiveCustomPresetId(null);
                }}
                onImportCustomLut={() => void handleImportCustomLut()}
                onDeleteCustomLut={(id) => void handleDeleteCustomLut(id)}
                onApplyCustomPreset={(p) => void handleApplyCustomPreset(p)}
                onSaveCustomPreset={handleSaveCustomPreset}
                onDeleteCustomPreset={(id) => void handleDeleteCustomPreset(id)}
                onChangeSkinProtection={(v) => {
                  setAdaptiveSkinProt(v);
                  setActiveCustomPresetId(null);
                }}
                onRunAiVision={handleRunAiVision}
                onOpenSettings={() => setShowSettings(true)}
              />
            )}

            {activeTab === "reference" && (
              <ReferenceTab
                reference={reference}
                savedLooks={savedLooks}
                colorMatch={refColorMatch}
                toneMatch={refToneMatch}
                skinProtection={refSkinProt}
                onBrowseReference={async () => {
                  const p = await chromaApi.pickImageFile(
                    "Select Reference Movie Still or Photo"
                  );
                  if (p) await handleLoadReferencePath(p);
                }}
                onPasteReference={handlePasteButton}
                onChangeColorMatch={setRefColorMatch}
                onChangeToneMatch={setRefToneMatch}
                onChangeSkinProtection={setRefSkinProt}
                onSaveLook={async (name) => {
                  const saved = await chromaApi.saveReferenceLook(name);
                  setSavedLooks((prev) =>
                    [...prev, saved].sort((a, b) =>
                      a.name.localeCompare(b.name)
                    )
                  );
                  setActiveSavedLookId(saved.id);
                  showToast(`Pinned "${saved.name}" to Saved Looks`);
                }}
                onSelectSavedLook={async (id) => {
                  try {
                    const payload = await chromaApi.selectSavedLook(id);
                    setReference(payload);
                    setActiveSavedLookId(id);
                  } catch (err) {
                    showToast(String(err), true);
                  }
                }}
                onDeleteSavedLook={async (id) => {
                  await chromaApi.deleteSavedLook(id);
                  setSavedLooks((prev) => prev.filter((l) => l.id !== id));
                  if (activeSavedLookId === id) {
                    setActiveSavedLookId(null);
                  }
                }}
              />
            )}

            {activeTab === "batch" && (
              <BatchTab
                externalSourceDir={openedFolderDir}
                fineTune={fineTune}
                activeAdaptiveStyle={adaptiveStyle}
                adaptiveSkinProtection={adaptiveSkinProt}
                activeReference={reference}
                refColorMatch={refColorMatch}
                refToneMatch={refToneMatch}
                refSkinProtection={refSkinProt}
                savedLooks={savedLooks}
                customLuts={customLuts}
                selectedCustomLutId={selectedCustomLutId}
                customPresets={customPresets}
                activePresetId={activeCustomPresetId}
                onApplyCustomPreset={(p) => void handleApplyCustomPreset(p)}
                onImportCustomLut={() => void handleImportCustomLut()}
                overlayConfig={overlayConfig}
                onOpenOverlayDrawer={() => setOverlayOpen(true)}
                onSpotCheckFile={handleLoadLocalPath}
                onStatusToast={showToast}
              />
            )}

            {activeTab === "live" && (
              <LiveCaptureTab
                tetherSession={tetherSession}
                busyConnectingTether={busyConnectingTether}
                busyTriggeringShutter={busyTriggeringShutter}
                lastTetherCameraId={settings.lastTetherCameraId}
                onConnectTetherCamera={handleConnectTetherCamera}
                onDisconnectTetherCamera={handleDisconnectTetherCamera}
                onTriggerTetherShutter={handleTriggerTetherShutter}
                activeFeedSelection={activeFeedSelection}
                inspectingStillWhileLive={inspectingStillWhileLive}
                lastCameraLabel={settings.lastCameraLabel}
                lastCameraResolution={
                  (["auto", "1080p", "720p"].includes(
                    settings.lastCameraResolution
                  )
                    ? settings.lastCameraResolution
                    : "auto") as CameraResolutionPreset
                }
                busyCapturingSnapshot={busyCapturingSnapshot}
                onConnectCameraFeed={handleConnectCameraFeed}
                onDisconnectCameraFeed={handleDisconnectCameraFeed}
                onReturnToLiveFeed={() => setInspectingStillWhileLive(false)}
                onTriggerCaptureFromSidebar={() => {
                  window.dispatchEvent(new CustomEvent("cb-trigger-snapshot"));
                }}
                status={liveStatus}
                detectingFileName={detectingFileName}
                watchDir={liveWatchDir}
                outputDir={liveOutputDir}
                onChangeWatchDir={setLiveWatchDir}
                onChangeOutputDir={setLiveOutputDir}
                liveGradeMode={liveGradeMode}
                onChangeLiveGradeMode={setLiveGradeMode}
                adaptiveStyle={adaptiveStyle}
                onChangeAdaptiveStyle={(s) => {
                  setAdaptiveStyle(s);
                  setActiveCustomPresetId(null);
                }}
                activeReference={reference}
                savedLooks={savedLooks}
                onSelectSavedLook={async (id) => {
                  try {
                    const payload = await chromaApi.selectSavedLook(id);
                    setReference(payload);
                    setActiveSavedLookId(id);
                  } catch (err) {
                    showToast(String(err), true);
                  }
                }}
                customLuts={customLuts}
                selectedCustomLutId={selectedCustomLutId}
                onSelectCustomLut={(id) => {
                  setSelectedCustomLutId(id);
                  setLiveGradeMode("custom_lut");
                  setActiveCustomPresetId(null);
                }}
                onImportCustomLut={() => void handleImportCustomLut()}
                customPresets={customPresets}
                activePresetId={activeCustomPresetId}
                onApplyCustomPreset={(p) => void handleApplyCustomPreset(p)}
                overlayConfig={overlayConfig}
                onChangeOverlayConfig={setOverlayConfig}
                onOpenOverlayDrawer={() => setOverlayOpen(true)}
                behavior={liveBehavior}
                onChangeBehavior={setLiveBehavior}
                exportFormat={liveExportFormat}
                onChangeExportFormat={setLiveExportFormat}
                jpegQuality={liveJpegQuality}
                onChangeJpegQuality={setLiveJpegQuality}
                autoPrint={liveAutoPrint}
                onChangeAutoPrint={setLiveAutoPrint}
                autoPrintJob={liveAutoPrintJob}
                onChangeAutoPrintJob={setLiveAutoPrintJob}
                boothModeEnabled={boothModeEnabled}
                onChangeBoothModeEnabled={setBoothModeEnabled}
                boothLayout={boothLayout}
                onChangeBoothLayout={setBoothLayout}
                boothCountdownSec={boothCountdownSec}
                onChangeBoothCountdownSec={setBoothCountdownSec}
                boothBgHex={boothBgHex}
                onChangeBoothBgHex={setBoothBgHex}
                boothCutMarks={boothCutMarks}
                onChangeBoothCutMarks={setBoothCutMarks}
                boothSequenceActive={boothSequenceActive}
                onStartBoothSequence={handleStartBoothSequence}
                onAbortBoothSequence={handleAbortBoothSequence}
                selectedPendingShot={selectedPendingLiveShot}
                busySavingShot={busySavingLiveShot}
                onStartWatching={handleStartLiveWatching}
                onPauseResumeWatching={handlePauseResumeLive}
                onStopWatching={handleStopLive}
                onSavePendingShot={handleSaveLivePendingShot}
              />
            )}
          </main>

          {/* Collapsible Overlay, Frame, Logo & Dynamic QR Section */}
          <OverlayPanel
            open={overlayOpen}
            onToggleOpen={() => setOverlayOpen((o) => !o)}
            config={overlayConfig}
            activeQrBadge={
              overlayConfig.enableQr && Boolean(effectivePreviewQrTemplate.trim())
                ? deliveryStatus?.config.qrSource === "google_drive"
                  ? "Drive QR"
                  : deliveryStatus?.config.qrSource === "local_wifi"
                  ? "Wi-Fi QR"
                  : "QR"
                : null
            }
            assets={overlayAssets}
            presets={overlayPresets}
            activePresetId={activeOverlayPresetId}
            onChange={setOverlayConfig}
            onPickPng={handlePickOverlayPng}
            onClearPng={handleClearOverlayPng}
            onSavePreset={async (name) => {
              const meta = await chromaApi.saveOverlayPreset(
                name,
                overlayConfig
              );
              setOverlayPresets((prev) =>
                [...prev, meta].sort((a, b) => a.name.localeCompare(b.name))
              );
              setActiveOverlayPresetId(meta.id);
              showToast(`Saved Event Preset "${meta.name}"`);
            }}
            onSelectPreset={async (id) => {
              try {
                const cfg = await chromaApi.loadOverlayPreset(id);
                setOverlayConfig(cfg);
                setActiveOverlayPresetId(id);
                showToast("Loaded Event Overlay Preset");
              } catch (err) {
                showToast(String(err), true);
              }
            }}
            onDeletePreset={async (id) => {
              await chromaApi.deleteOverlayPreset(id);
              setOverlayPresets((prev) => prev.filter((p) => p.id !== id));
              if (activeOverlayPresetId === id) {
                setActiveOverlayPresetId(null);
              }
            }}
          />

          {/* Collapsible Fine-Tune, Skin Smoothing & Split Tone Section */}
          <FineTunePanel fineTune={fineTune} onChange={setFineTune} />

          {/* Docked Inspector Export & Print Footer */}
          <footer className="px-3 py-2.5 bg-[#232323] border-t border-[#333333] space-y-2 shrink-0">
            <div className="grid grid-cols-[62px_1fr_40px] items-center gap-2">
              <span className="text-[11px] font-medium text-[#dfdfdf]">
                Intensity
              </span>
              <input
                type="range"
                min={0}
                max={100}
                step={1}
                value={Math.round(fineTune.intensity * 100)}
                onChange={(e) =>
                  setFineTune({
                    ...fineTune,
                    intensity: Number(e.target.value) / 100,
                  })
                }
                onDoubleClick={() =>
                  setFineTune({ ...fineTune, intensity: 1.0 })
                }
                title="Global grade, skin smoothing & sharpening blend intensity (double-click for 100%)"
                className="cb-slider"
              />
              <span className="text-[11px] text-right font-medium text-[#e5e5e5] tabular-nums">
                {Math.round(fineTune.intensity * 100)}%
              </span>
            </div>

            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={handleExportCube}
                title="Export 33×33×33 .cube 3D LUT file"
                className="flex items-center justify-center gap-1 px-2.5 py-1.5 rounded bg-[#2d2d2d] hover:bg-[#3a3a3a] border border-[#404040] text-[11px] text-[#e2e2e2] cursor-pointer"
              >
                <Download className="w-3.5 h-3.5" />
                <span>.cube</span>
              </button>

              <button
                type="button"
                disabled={!loadedImage}
                onClick={handleOpenToolbarPrint}
                title="Open Direct Print & In-App Paper Preview (P)"
                className="flex items-center justify-center gap-1 px-2.5 py-1.5 rounded bg-[#2d2d2d] hover:bg-[#3a3a3a] disabled:opacity-40 border border-[#404040] text-[11px] text-[#e2e2e2] cursor-pointer"
              >
                <Printer className="w-3.5 h-3.5 text-[#89f0c2]" />
                <span>Print</span>
              </button>

              <button
                type="button"
                disabled={!loadedImage || busyApplying}
                onClick={handleSaveStandaloneImage}
                title="Export full-resolution graded & cropped photo (composites active Frame, Logo & QR)"
                className="flex-1 flex items-center justify-center gap-1.5 py-1.5 px-3 rounded bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-45 text-white font-semibold text-[11.5px] transition-colors cursor-pointer"
              >
                {busyApplying ? (
                  <RefreshCw className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <ImageDown className="w-3.5 h-3.5" />
                )}
                <span>Save Photo</span>
              </button>
            </div>
          </footer>
        </aside>
      </div>

      {showNewEventModal && (
        <EventSessionModal
          defaultOutputFolder={liveOutputDir}
          defaultHotFolder={liveWatchDir}
          defaultGradePreset={currentEventGradePreset}
          defaultFineTune={fineTune}
          defaultOverlayPresetId={activeOverlayPresetId}
          defaultQrUrlTemplate={overlayConfig.qrUrlTemplate}
          defaultPrinter={
            liveAutoPrintJob.printerName || settings.lastPrinterName
          }
          savedLooks={savedLooks}
          customLuts={customLuts}
          overlayPresets={overlayPresets}
          onCreate={handleCreateEventSession}
          onClose={() => setShowNewEventModal(false)}
        />
      )}

      {showShortcutsModal && (
        <ShortcutsModal onClose={() => setShowShortcutsModal(false)} />
      )}

      <GuestDeliveryDrawer
        open={guestDeliveryOpen}
        status={deliveryStatus}
        activeSession={activeEventSession}
        liveWallOpen={liveWallOpen}
        onStatusChange={setDeliveryStatus}
        onSessionUpdated={(updatedSess) => {
          activeEventSessionRef.current = updatedSess;
          setActiveEventSession(updatedSess);
          setEventSessions((prev) =>
            prev.map((s) => (s.id === updatedSess.id ? updatedSess : s))
          );
        }}
        onEnableOverlayQr={() =>
          setOverlayConfig((prev) =>
            prev.enableQr ? prev : { ...prev, enableQr: true }
          )
        }
        onOpenEventQrCardModal={() => setShowEventQrCardModal(true)}
        onToggleLiveWall={() => void handleToggleLiveWallWindow()}
        onClose={() => setGuestDeliveryOpen(false)}
        onStatusToast={showToast}
      />

      <EventQrCardModal
        open={showEventQrCardModal}
        folderUrl={
          deliveryStatus?.activeEventDriveFolderUrl ||
          activeEventSession?.driveFolderUrl ||
          (deliveryStatus?.activeEventDriveFolderId
            ? `https://drive.google.com/drive/folders/${deliveryStatus.activeEventDriveFolderId}`
            : "")
        }
        defaultHeadline={activeEventSession?.name || "Event Photo Gallery"}
        defaultFooterNote={
          activeEventSession?.date || new Date().toISOString().slice(0, 10)
        }
        outputFolder={liveOutputDir}
        defaultLogoPath={overlayConfig.logoPath}
        defaultPrinterName={
          liveAutoPrintJob.printerName || settings.lastPrinterName
        }
        onClose={() => setShowEventQrCardModal(false)}
        onStatusToast={showToast}
      />

      <PrintQueueDrawer
        open={printQueueOpen}
        snapshot={printQueueSnapshot}
        onSnapshotChange={setPrintQueueSnapshot}
        onClose={() => setPrintQueueOpen(false)}
        onStatusToast={showToast}
      />

      {printModalTarget.open && (
        <PrintModal
          defaultPrinterName={
            liveAutoPrintJob.printerName || settings.lastPrinterName
          }
          defaultPaperSize={settings.lastPaperSize}
          hasActiveOverlays={hasAnyActiveOverlay}
          targetLabel={printModalTarget.label}
          onPrint={handleExecutePrint}
          onPreviewPrintFile={handleExecutePreviewPrintFile}
          onOpenLastPrintPreview={handleOpenLastPrintPreview}
          onOpenPrintQueue={() => setPrintQueueOpen(true)}
          onStatusToast={showToast}
          onClose={() =>
            setPrintModalTarget((prev) => ({ ...prev, open: false }))
          }
        />
      )}

      {inAppPrintPreview && (
        <PrintPreviewModal
          preview={inAppPrintPreview.payload}
          cacheNonce={inAppPrintPreview.cacheNonce}
          printJob={inAppPrintPreview.printJob}
          appDisplayDataUrl={inAppPrintPreview.appDisplayDataUrl}
          onPrintExistingFile={handlePrintExistingPreviewFile}
          onStatusToast={showToast}
          onClose={() => setInAppPrintPreview(null)}
        />
      )}

      {showSettings && (
        <SettingsModal
          settings={settings}
          onSave={async (next) => {
            await chromaApi.updateAppSettings(next);
            setSettings(next);
            showToast("Preferences saved");
          }}
          onClose={() => setShowSettings(false)}
        />
      )}
    </div>
  );
};
