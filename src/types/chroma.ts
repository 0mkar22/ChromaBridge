export type AdaptiveStyle =
  | "auto_balance"
  | "cinematic_complementary"
  | "film_emulation"
  | "moody_editorial";

export interface PaletteSwatch {
  hex: string;
  rgb: [number, number, number];
  lab: [number, number, number];
  weight: number;
}

export interface ImageDiagnostics {
  width: number;
  height: number;
  histogramLuma: number[];
  histogramR: number[];
  histogramG: number[];
  histogramB: number[];
  meanLuma: number;
  p1Luma: number;
  p99Luma: number;
  dynamicRangeStops: number;
  shadowClipPct: number;
  highlightClipPct: number;
  brightnessScore?: number;
  shadowHeadroomPct?: number;
  highlightHeadroomPct?: number;
  sharpnessScore?: number;
  noiseEstimate?: number;
  labMeanA: number;
  labMeanB: number;
  neutralCastA: number;
  neutralCastB: number;
  castDescription: string;
  dominantPalette: PaletteSwatch[];
  skinPixelPct: number;
  skinMeanLab: [number, number, number] | null;
}

export interface AdaptiveProposal {
  style: AdaptiveStyle;
  title: string;
  subtitle: string;
  rationale: string;
  recommendedSkinProtection: number;
  recommendedBrightness?: number;
  recommendedSharpness?: number;
}

export interface AiVisionRefinement {
  sceneType: string;
  lightingSummary: string;
  tempOffset: number;
  tintOffset: number;
  contrastOffset: number;
  saturationScale: number;
  skinProtectionFloor: number;
}

export interface LoadedImagePayload {
  sourceLabel: string;
  sourcePath?: string | null;
  sourceIsRaw: boolean;
  origWidth: number;
  origHeight: number;
  proxyWidth: number;
  proxyHeight: number;
  proxyDataUrl: string;
  diagnostics: ImageDiagnostics;
  proposals: AdaptiveProposal[];
  warnings: string[];
}

export interface ReferenceAnalysisPayload {
  name: string;
  thumbDataUrl: string;
  palette: PaletteSwatch[];
  lumaCurvePreview: number[];
  meanL: number;
}

export interface SavedLookMeta {
  id: string;
  name: string;
  thumbDataUrl: string;
  palette: PaletteSwatch[];
  lumaCurvePreview: number[];
}

export interface FineTuneParams {
  intensity: number; // 0.0 .. 1.0
  temperature: number; // -100 .. 100
  tint: number; // -100 .. 100
  brightness: number; // -100 .. 100
  contrast: number; // -100 .. 100
  vibrance: number; // -100 .. 100
  skinSmoothing: number; // 0 .. 100 (spatial post-LUT skin-masked bilateral smoothing)
  sharpness: number; // 0 .. 100 (spatial post-LUT luminance USM)
  shadowHue: number; // 0 .. 360
  shadowSat: number; // 0 .. 100
  highlightHue: number; // 0 .. 360
  highlightSat: number; // 0 .. 100
}

export const DEFAULT_FINE_TUNE: FineTuneParams = {
  intensity: 1.0,
  temperature: 0,
  tint: 0,
  brightness: 0,
  contrast: 0,
  vibrance: 0,
  skinSmoothing: 0,
  sharpness: 0,
  shadowHue: 210,
  shadowSat: 0,
  highlightHue: 40,
  highlightSat: 0,
};

export type CropAspectPreset =
  | "free"
  | "original"
  | "4x6"
  | "5x7"
  | "1x1"
  | "4x5"
  | "16x9";

export interface CropStraightenParams {
  x: number;
  y: number;
  width: number;
  height: number;
  straightenDeg: number;
  quarterTurnsCw: number;
  aspectPreset: CropAspectPreset;
  aspectLandscape: boolean;
}

export const DEFAULT_CROP_STRAIGHTEN: CropStraightenParams = {
  x: 0,
  y: 0,
  width: 1,
  height: 1,
  straightenDeg: 0,
  quarterTurnsCw: 0,
  aspectPreset: "original",
  aspectLandscape: true,
};

export type GradeSpec =
  | {
      mode: "adaptive";
      style: AdaptiveStyle;
      skinProtection: number;
    }
  | {
      mode: "reference";
      colorMatch: number;
      toneMatch: number;
      skinProtection: number;
    }
  | {
      mode: "custom_lut";
      lutId: string;
      skinProtection: number;
    };

export interface PreviewLutPayload {
  size: number;
  data: number[];
  gradeTitle: string;
}

// --- Feature 2: Custom PNG Frame, Logo & Dynamic QR Code Overlay Types ---

export type Anchor9 =
  | "top_left"
  | "top_center"
  | "top_right"
  | "middle_left"
  | "center"
  | "middle_right"
  | "bottom_left"
  | "bottom_center"
  | "bottom_right";

export type QrPlacementMode = "anchor" | "custom_xy";
export type QrEcLevel = "m" | "q";

export interface OverlayConfig {
  enableFrame: boolean;
  landscapeFramePath: string | null;
  portraitFramePath: string | null;

  enableLogo: boolean;
  logoPath: string | null;
  logoAnchor: Anchor9;
  logoScalePct: number;
  logoMarginPct: number;
  logoOpacityPct: number;

  enableQr: boolean;
  qrUrlTemplate: string;
  qrPlacement: QrPlacementMode;
  qrAnchor: Anchor9;
  qrMarginPct: number;
  qrLandscapeXyPct: [number, number];
  qrPortraitXyPct: [number, number];
  qrSeparatePortraitXy: boolean;
  qrSizePct: number;
  qrFgHex: string;
  qrBgHex: string;
  qrQuietModules: number;
  qrRoundedCard: boolean;
  qrEcLevel: QrEcLevel;

  alsoSaveCleanCopy: boolean;
}

export const DEFAULT_OVERLAY_CONFIG: OverlayConfig = {
  enableFrame: false,
  landscapeFramePath: null,
  portraitFramePath: null,
  enableLogo: false,
  logoPath: null,
  logoAnchor: "bottom_left",
  logoScalePct: 14,
  logoMarginPct: 3.5,
  logoOpacityPct: 92,
  enableQr: false,
  qrUrlTemplate: "",
  qrPlacement: "anchor",
  qrAnchor: "bottom_right",
  qrMarginPct: 3.5,
  qrLandscapeXyPct: [94, 92],
  qrPortraitXyPct: [92, 94],
  qrSeparatePortraitXy: false,
  qrSizePct: 11.5,
  qrFgHex: "#000000",
  qrBgHex: "#FFFFFF",
  qrQuietModules: 2,
  qrRoundedCard: true,
  qrEcLevel: "m",
  alsoSaveCleanCopy: false,
};

export interface OverlayAssetPreview {
  path: string;
  fileName: string;
  width: number;
  height: number;
  dataUrl: string;
}

export interface OverlayVisualAssets {
  landscapeFrame: OverlayAssetPreview | null;
  portraitFrame: OverlayAssetPreview | null;
  logo: OverlayAssetPreview | null;
  qrPreview: QrPreviewPayload | null;
}

export interface QrPreviewPayload {
  dataUrl: string;
  resolvedUrl: string;
  smallSizeWarning: boolean;
  cardPx: number;
}

export interface QrBooleanMatrix {
  size: number;
  modules: boolean[];
}

export interface OverlayPresetMeta {
  id: string;
  name: string;
  hasFrame: boolean;
  hasLogo: boolean;
  hasQr: boolean;
}

// --- Feature 3: Direct Printing Types ---

export interface PrinterInfo {
  name: string;
  isDefault: boolean;
  status: string;
  isOffline: boolean;
}

export type PaperSizePreset =
  | "4x6"
  | "5x7"
  | "6x8"
  | "a4"
  | "letter"
  | "printer_default";

export type PrintFitMode = "fill_borderless" | "fit";
export type PrintOrientation = "auto" | "portrait" | "landscape";
export type PrintMediaType =
  | "auto_photo"
  | "driver_default"
  | "photo_glossy"
  | "photo_high_gloss"
  | "photo_semi_gloss"
  | "photo_matte"
  | "plain";

export interface PrintJobConfig {
  printerName: string;
  paperSize: PaperSizePreset;
  fitMode: PrintFitMode;
  orientation: PrintOrientation;
  copies: number;
  mediaType?: PrintMediaType;
}

export interface PrintExecutionReport {
  printerName: string;
  borderlessRequested: boolean;
  borderlessApplied: boolean;
  effectiveMediaSize: string | null;
  effectiveMediaType: string | null;
  warning: string | null;
}

export interface PrintPreviewPayload {
  filePath: string;
  previewDataUrl: string;
  width: number;
  height: number;
  paperSize: PaperSizePreset;
  paperWidthInches: number;
  paperHeightInches: number;
  effectiveDpi: number;
  orientation: "portrait" | "landscape";
  fitMode: PrintFitMode;
  borderlessRequested: boolean;
  iccProfile: string;
}

export interface LiveSceneAnalysisPayload {
  diagnostics: ImageDiagnostics;
  proposals: AdaptiveProposal[];
  previewLut: PreviewLutPayload;
  sceneLighting: string;
  exposureStatus: string;
}

// --- Feature 1: Live Camera Auto-Import Types ---

export type LiveProcessingBehavior = "auto_grade_and_save" | "preview_first";
export type LiveExportFormat = "jpeg" | "png";

export interface LiveCaptureDynamicSettings {
  grade: GradeSpec;
  fineTune: FineTuneParams;
  overlay: OverlayConfig;
  behavior: LiveProcessingBehavior;
  exportFormat: LiveExportFormat;
  jpegQuality: number;
  autoPrint: boolean;
  printConfig: PrintJobConfig | null;
  manualRotationDeg?: number;
  suppressIndividualAutoPrint?: boolean;
}

export interface LiveCaptureStartRequest {
  watchDir: string;
  outputDir: string;
  settings: LiveCaptureDynamicSettings;
}

export interface LiveCaptureStatus {
  running: boolean;
  paused: boolean;
  watchDir: string | null;
  outputDir: string | null;
  shotsCaptured: number;
}

export interface CameraPhotoDetectedEvent {
  path: string;
  fileName: string;
}

export interface CameraPhotoLoadedEvent {
  shotIndex: number;
  sourcePath: string;
  fileName: string;
  isRaw: boolean;
  thumbDataUrl: string;
  imagePayload: LoadedImagePayload;
  autoSaveQueued: boolean;
}

export interface CameraPhotoSavedEvent {
  shotIndex: number;
  sourcePath: string;
  savedPath: string;
  cleanPath: string | null;
  resolvedQrUrl: string | null;
}

export interface CameraPhotoPrintedEvent {
  shotIndex: number;
  savedPath: string;
  printerName: string;
  success: boolean;
  error: string | null;
}

export interface LiveFilmstripItem {
  shotIndex: number;
  sourcePath: string;
  fileName: string;
  isRaw: boolean;
  thumbDataUrl: string;
  imagePayload?: LoadedImagePayload | null;
  status: "saving" | "pending" | "saved";
  savedPath: string | null;
  cleanPath: string | null;
  printed: boolean;
}

// --- Batch Types ---

export type FormatFilter = "all" | "raw_only" | "standard_only";
export type BatchExportFormat = "keep_original" | "jpeg" | "png" | "tiff16";

export interface BatchFileItem {
  path: string;
  relPath: string;
  fileName: string;
  extension: string;
  isRaw: boolean;
  sizeBytes: number;
}

export interface BatchScanResult {
  sourceDir: string;
  resolvedOutputDir: string;
  items: BatchFileItem[];
  rawCount: number;
  standardCount: number;
}

export type BatchStrategy =
  | {
      mode: "adaptive_per_image";
      style: AdaptiveStyle;
      skinProtection: number;
    }
  | {
      mode: "reference_match";
      colorMatch: number;
      toneMatch: number;
      skinProtection: number;
      savedLookId: string | null;
    }
  | {
      mode: "custom_lut";
      lutId: string;
      skinProtection: number;
    };

export interface BatchJobRequest {
  sourceDir: string;
  outputDir: string | null;
  filter: FormatFilter;
  includeSubfolders: boolean;
  strategy: BatchStrategy;
  fineTune: FineTuneParams;
  exportFormat: BatchExportFormat;
  jpegQuality: number;
  overlay?: OverlayConfig | null;
}

export interface BatchProgressEvent {
  completed: number;
  total: number;
  currentFile: string;
  fileType: string;
  elapsedMs: number;
  failedCount: number;
}

export interface SkippedFile {
  path: string;
  reason: string;
}

export interface BatchSummary {
  total: number;
  succeeded: number;
  failed: number;
  cancelled: boolean;
  elapsedMs: number;
  outputDir: string;
  skippedFiles: SkippedFile[];
}

export interface ThumbnailPayload {
  path: string;
  dataUrl: string;
  origWidth: number;
  origHeight: number;
  isRaw: boolean;
}

export interface AppSettings {
  geminiApiKey: string;
  rawConcurrency: number;
  lastLiveWatchDir: string;
  lastLiveOutputDir: string;
  lastPrinterName: string;
  lastPaperSize: string;
  lastCameraLabel: string;
  lastCameraResolution: string;
  lastTetherCameraId: string;
  lastEventSessionId: string | null;
}

// --- Direct Camera Detection & Live Feed Types ---

export interface UsbCameraDevice {
  friendlyName: string;
  deviceClass: string;
  instanceId: string;
  isUsbStillHint: boolean;
}

export type CameraResolutionPreset = "auto" | "1080p" | "720p";
export type LiveCaptureSourceMode = "usb_tether" | "camera_feed" | "hot_folder";

export type TetherVendor =
  | "sony"
  | "canon"
  | "nikon"
  | "fujifilm"
  | "panasonic"
  | "generic_ptp";

export type TetherTransportKind =
  | "windows_wpd_ptp"
  | "g_photo2"
  | "mass_storage_warning";

export type TetherCameraStatus =
  | { state: "ready" }
  | { state: "busy"; hint: string }
  | { state: "mass_storage_mode"; hint: string };

export interface TetherCameraInfo {
  id: string;
  model: string;
  manufacturer: string;
  vendor: TetherVendor;
  transport: TetherTransportKind;
  connectionLabel: string;
  status: TetherCameraStatus;
  supportsLiveView: boolean;
  supportsRemoteShutter: boolean;
}

export interface ConnectTetherRequest {
  cameraId: string;
  cameraModel: string;
  vendor: TetherVendor;
  transport: TetherTransportKind;
  outputDir: string;
  settings: LiveCaptureDynamicSettings;
}

export interface TetherSessionStatus {
  connected: boolean;
  cameraId: string | null;
  cameraModel: string | null;
  vendor: TetherVendor | null;
  outputDir: string | null;
  liveViewStreaming: boolean;
  supportsLiveView: boolean;
  shotsCaptured: number;
}

export interface TetherSessionErrorEvent {
  message: string;
  disconnected: boolean;
}

export interface LiveFeedSelectionConfig {
  deviceId: string;
  deviceLabel: string;
  resolution: CameraResolutionPreset;
}

export interface SnapshotCaptureResult {
  shotIndex: number;
  sourcePath: string;
  thumbDataUrl: string;
  imagePayload: LoadedImagePayload;
  savedPath: string | null;
  cleanPath: string | null;
  resolvedQrUrl: string | null;
  printed: boolean;
  printError: string | null;
}

export interface PhotoCullState {
  rating: number; // 0..5
  rejected: boolean;
}

export type CullFilterMode = "all" | "rated_3_plus" | "hide_rejected";

export type EventGradePreset =
  | {
      mode: "adaptive";
      style: AdaptiveStyle;
      skinProtection: number;
    }
  | {
      mode: "reference";
      savedLookId: string | null;
      colorMatch: number;
      toneMatch: number;
      skinProtection: number;
    }
  | {
      mode: "custom_lut";
      lutId: string;
      skinProtection: number;
    };

export interface CustomLutMeta {
  id: string;
  name: string;
  originalSize: number;
  createdAt: string;
}

export interface CustomPreset {
  id: string;
  name: string;
  grade: EventGradePreset;
  fineTune: FineTuneParams;
  createdAt: string;
}

export interface SessionSnapshotRecord {
  shotIndex: number;
  sourcePath: string;
  fileName: string;
  isRaw: boolean;
  thumbDataUrl: string;
  status: string;
  savedPath: string | null;
  cleanPath: string | null;
  printed: boolean;
}

export interface EventSession {
  id: string;
  name: string;
  date: string;
  outputFolder: string;
  hotFolder: string;
  activeGradePreset: EventGradePreset;
  fineTuneState: FineTuneParams;
  overlayPresetId: string | null;
  qrUrlTemplate: string;
  selectedPrinter: string;
  printCount: number;
  photoCull?: Record<string, PhotoCullState>;
  driveFolderId?: string | null;
  driveFolderName?: string | null;
  driveFolderUrl?: string | null;
  capturedSnapshots?: SessionSnapshotRecord[];
  shotCounter?: number;
  createdAt: string;
}

export interface CreateEventSessionRequest {
  name: string;
  date: string;
  outputFolder: string;
  hotFolder: string;
  activeGradePreset: EventGradePreset;
  fineTuneState: FineTuneParams;
  overlayPresetId: string | null;
  qrUrlTemplate: string;
  selectedPrinter: string;
}

export type WorkspaceTab = "edit" | "reference" | "live" | "batch";

// --- Phase 11: Multi-Printer Print Queue, Calibration, Paper-Tray & Photo Booth Types ---

export type PrintQueueJobStatus =
  | "queued"
  | "printing"
  | "completed"
  | "failed";

export interface PrinterPoolConfig {
  enabledPrinters: string[];
  loadBalanceEnabled: boolean;
}

export interface PrinterCalibrationProfile {
  printerName: string;
  brightnessTrim: number;
  contrastTrim: number;
  temperatureTrim: number;
  tintTrim: number;
  mediaTypeOverride: PrintMediaType | null;
  trayCapacity: number;
  remainingSheets: number;
}

export interface TrayConsumptionReport {
  printerName: string;
  copiesConsumed: number;
  trayCapacity: number;
  remainingSheets: number;
  lowPaperAlert: boolean;
}

export interface PrintQueueJob {
  id: string;
  label: string;
  status: PrintQueueJobStatus;
  targetPrinter: string;
  copies: number;
  paperSize: PaperSizePreset;
  fitMode: PrintFitMode;
  orientation: PrintOrientation;
  mediaType: PrintMediaType;
  thumbDataUrl: string;
  spoolBasePath: string;
  borderlessApplied: boolean | null;
  errorReason: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface PrintQueueCounts {
  queued: number;
  printing: number;
  completed: number;
  failed: number;
}

export interface PrintQueueSnapshot {
  jobs: PrintQueueJob[];
  poolConfig: PrinterPoolConfig;
  printerProfiles: PrinterCalibrationProfile[];
  counts: PrintQueueCounts;
}

export interface PrintJobCompletedEvent {
  jobId: string;
  label: string;
  printerName: string;
  copies: number;
  borderlessApplied: boolean;
  trayReport: TrayConsumptionReport;
  updatedSession: EventSession | null;
}

export type PhotoBoothLayoutKind =
  | "single_shot"
  | "two_up"
  | "four_up_grid"
  | "double_strip_3"
  | "double_strip";

export type PhotoBoothCountdownSec = 0 | 3 | 5;

export interface PhotoBoothSheetOptions {
  layout: PhotoBoothLayoutKind;
  backgroundHex: string;
  drawCenterCutMarks: boolean;
}

export interface ComposePhotoBoothResult {
  shotIndex: number;
  fileName: string;
  sourcePath: string;
  thumbDataUrl: string;
  imagePayload: LoadedImagePayload;
  savedPath: string | null;
  resolvedQrUrl: string | null;
  queuedPrintJob: PrintQueueJob | null;
  printError: string | null;
}

// --- Phase 12: Instant Guest Delivery (Google Drive v3, Offline Wi-Fi & Guest Live Wall) ---

export type QrDeliverySource =
  | "manual_template"
  | "google_drive"
  | "local_wifi";

export type GDriveQrLinkMode =
  | "file_view"
  | "direct_download"
  | "event_folder";

export type GDriveUploadStatus =
  | "uploading"
  | "uploaded"
  | "queued_offline"
  | "failed";

export interface GDriveAppFolderMeta {
  folderId: string;
  folderName: string;
  folderUrl: string;
  rootFolderId: string;
  createdAt: string;
}

export interface GDriveUploadJob {
  id: string;
  photoId: string;
  sourceKey: string;
  filePath: string;
  fileName: string;
  targetFileId: string | null;
  driveFolderId: string;
  status: GDriveUploadStatus;
  attempts: number;
  nextRetryUnix: number;
  webUrl: string | null;
  errorReason: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface GDriveUploadCounts {
  uploading: number;
  uploaded: number;
  queuedOffline: number;
  failed: number;
}

export interface GDriveStatusSnapshot {
  connected: boolean;
  email: string;
  clientId: string;
  hasClientSecret: boolean;
  oauthInProgress: boolean;
  cachedIdCount: number;
  lastPoolError?: string | null;
  appFolders: GDriveAppFolderMeta[];
  jobs: GDriveUploadJob[];
  counts: GDriveUploadCounts;
}

export interface LocalWifiServerStatus {
  running: boolean;
  bindAddr: string;
  port: number;
  detectedLanIp: string;
  availableLanIps: string[];
  baseUrl: string;
  enableGallery: boolean;
  sharedPhotoCount: number;
}

export interface LiveWallConfig {
  eventTitle: string;
  showLogoBadge: boolean;
  showQrCard: boolean;
  idleSlideshowTimeoutSec: number;
  slideshowIntervalSec: number;
}

export interface GuestDeliveryConfig {
  qrSource: QrDeliverySource;
  gdriveAutoUpload: boolean;
  gdriveLinkMode: GDriveQrLinkMode;
  wifiEnabled: boolean;
  wifiPort: number;
  wifiHostOverride: string;
  wifiEnableGallery: boolean;
  liveWall: LiveWallConfig;
}

export interface GuestDeliveryStatusPayload {
  config: GuestDeliveryConfig;
  gdrive: GDriveStatusSnapshot;
  wifi: LocalWifiServerStatus;
  activeEventDriveFolderId: string | null;
  activeEventDriveFolderName: string | null;
  activeEventDriveFolderUrl: string | null;
}

export interface LiveWallShotItem {
  photoId: string;
  sourceKey: string;
  fileName: string;
  shotIndex: number;
  imageDataUrl: string;
  photoUrl?: string | null;
  qrDataUrl: string | null;
  qrUrl: string | null;
  sessionId?: string | null;
  capturedAtMs: number;
}

export interface LiveWallSnapshot {
  config: LiveWallConfig;
  effectiveEventTitle: string;
  logoDataUrl: string | null;
  latestShot: LiveWallShotItem | null;
  slideshowPool: LiveWallShotItem[];
}
