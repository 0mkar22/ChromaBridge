import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import type {
  AiVisionRefinement,
  AdaptiveProposal,
  AppSettings,
  BatchJobRequest,
  BatchProgressEvent,
  BatchScanResult,
  BatchSummary,
  CameraPhotoDetectedEvent,
  CameraPhotoLoadedEvent,
  CameraPhotoPrintedEvent,
  CameraPhotoSavedEvent,
  ConnectTetherRequest,
  CreateEventSessionRequest,
  CropStraightenParams,
  CustomLutMeta,
  CustomPreset,
  EventGradePreset,
  EventSession,
  FineTuneParams,
  FormatFilter,
  GDriveStatusSnapshot,
  GradeSpec,
  GuestDeliveryConfig,
  GuestDeliveryStatusPayload,
  LiveCaptureDynamicSettings,
  LiveCaptureStartRequest,
  LiveCaptureStatus,
  LiveSceneAnalysisPayload,
  LiveWallShotItem,
  LiveWallSnapshot,
  LoadedImagePayload,
  OverlayAssetPreview,
  OverlayConfig,
  OverlayPresetMeta,
  PhotoBoothSheetOptions,
  PreviewLutPayload,
  ComposePhotoBoothResult,
  PrinterCalibrationProfile,
  PrintExecutionReport,
  PrinterInfo,
  PrinterPoolConfig,
  PrintJobCompletedEvent,
  PrintJobConfig,
  PrintPreviewPayload,
  PrintQueueJob,
  PrintQueueSnapshot,
  QrBooleanMatrix,
  QrEcLevel,
  QrPreviewPayload,
  ReferenceAnalysisPayload,
  SavedLookMeta,
  SnapshotCaptureResult,
  TetherCameraInfo,
  TetherSessionErrorEvent,
  TetherSessionStatus,
  ThumbnailPayload,
  UsbCameraDevice,
} from "../types/chroma";

export const ALL_SUPPORTED_IMAGE_EXTENSIONS = [
  "jpg",
  "jpeg",
  "png",
  "webp",
  "tif",
  "tiff",
  "cr2",
  "cr3",
  "nef",
  "arw",
  "dng",
];

export const chromaApi = {
  loadLocalImage: (path: string) =>
    invoke<LoadedImagePayload>("load_local_image", { path }),

  loadClipboardImage: (bytesBase64: string, label: string) =>
    invoke<LoadedImagePayload>("load_clipboard_image", { bytesBase64, label }),

  loadReferenceFromPath: (path: string) =>
    invoke<ReferenceAnalysisPayload>("load_reference_from_path", { path }),

  loadReferenceFromBytes: (bytesBase64: string, name: string) =>
    invoke<ReferenceAnalysisPayload>("load_reference_from_bytes", {
      bytesBase64,
      name,
    }),

  saveReferenceLook: (name: string) =>
    invoke<SavedLookMeta>("save_reference_look", { name }),

  listSavedLooks: () => invoke<SavedLookMeta[]>("list_saved_looks"),

  selectSavedLook: (id: string) =>
    invoke<ReferenceAnalysisPayload>("select_saved_look", { id }),

  deleteSavedLook: (id: string) => invoke<void>("delete_saved_look", { id }),

  computePreviewLut: (grade: GradeSpec) =>
    invoke<PreviewLutPayload>("compute_preview_lut", { grade }),

  exportCubeLut: (
    grade: GradeSpec,
    fineTune: FineTuneParams,
    destPath: string
  ) => invoke<string>("export_cube_lut", { grade, fineTune, destPath }),

  exportStandaloneGradedImage: (
    sourcePath: string | null,
    destPath: string,
    grade: GradeSpec,
    fineTune: FineTuneParams,
    overlay?: OverlayConfig | null,
    crop?: CropStraightenParams | null
  ) =>
    invoke<string>("export_standalone_graded_image", {
      sourcePath,
      destPath,
      grade,
      fineTune,
      overlay: overlay ?? null,
      crop: crop ?? null,
    }),

  refineAiVision: () =>
    invoke<[AiVisionRefinement, AdaptiveProposal[]]>("refine_ai_vision"),

  scanBatchFolder: (
    sourceDir: string,
    outputDir: string | null,
    filter: FormatFilter,
    includeSubfolders: boolean
  ) =>
    invoke<BatchScanResult>("scan_batch_folder", {
      config: {
        sourceDir,
        outputDir,
        filter,
        includeSubfolders,
      },
    }),

  extractThumbnail: (path: string, maxEdge = 220) =>
    invoke<ThumbnailPayload>("extract_thumbnail", { path, maxEdge }),

  startBatchGrade: (job: BatchJobRequest) =>
    invoke<BatchSummary>("start_batch_grade", { job }),

  cancelBatchGrade: () => invoke<void>("cancel_batch_grade"),

  getAppSettings: () => invoke<AppSettings>("get_app_settings"),

  updateAppSettings: (settings: AppSettings) =>
    invoke<void>("update_app_settings", { settings }),

  // --- Feature 1: Live Camera Auto-Import ---

  detectDcimFolders: () => invoke<string[]>("detect_dcim_folders"),

  startLiveCapture: (config: LiveCaptureStartRequest) =>
    invoke<LiveCaptureStatus>("start_live_capture", { config }),

  updateLiveCaptureSettings: (settings: LiveCaptureDynamicSettings) =>
    invoke<void>("update_live_capture_settings", { settings }),

  pauseLiveCapture: (paused: boolean) =>
    invoke<LiveCaptureStatus>("pause_live_capture", { paused }),

  stopLiveCapture: () => invoke<void>("stop_live_capture"),

  getLiveCaptureStatus: () =>
    invoke<LiveCaptureStatus>("get_live_capture_status"),

  saveLivePhoto: (
    sourcePath: string,
    outputDir: string,
    shotIndex: number,
    settings: LiveCaptureDynamicSettings
  ) =>
    invoke<{
      savedPath: string;
      cleanPath: string | null;
      resolvedQrUrl: string | null;
      printed: boolean;
    }>("save_live_photo", {
      request: {
        sourcePath,
        outputDir,
        shotIndex,
        settings,
      },
    }),

  onCameraPhotoDetected: (
    handler: (ev: CameraPhotoDetectedEvent) => void
  ): Promise<UnlistenFn> =>
    listen<CameraPhotoDetectedEvent>("camera-photo-detected", (e) =>
      handler(e.payload)
    ),

  onCameraPhotoLoaded: (
    handler: (ev: CameraPhotoLoadedEvent) => void
  ): Promise<UnlistenFn> =>
    listen<CameraPhotoLoadedEvent>("camera-photo-loaded", (e) =>
      handler(e.payload)
    ),

  onCameraPhotoSaved: (
    handler: (ev: CameraPhotoSavedEvent) => void
  ): Promise<UnlistenFn> =>
    listen<CameraPhotoSavedEvent>("camera-photo-saved", (e) =>
      handler(e.payload)
    ),

  onCameraPhotoPrinted: (
    handler: (ev: CameraPhotoPrintedEvent) => void
  ): Promise<UnlistenFn> =>
    listen<CameraPhotoPrintedEvent>("camera-photo-printed", (e) =>
      handler(e.payload)
    ),

  onCameraWatcherError: (
    handler: (msg: string) => void
  ): Promise<UnlistenFn> =>
    listen<{ message: string }>("camera-watcher-error", (e) =>
      handler(e.payload.message)
    ),

  // --- Feature 2: PNG Frame, Logo & Crisp Dynamic QR ---

  loadOverlayAssetPreview: (path: string) =>
    invoke<OverlayAssetPreview>("load_overlay_asset_preview", { path }),

  generateQrPreview: (params: {
    urlTemplate: string;
    sampleFileName: string;
    shotIndex: number;
    sizePct: number;
    fgHex: string;
    bgHex: string;
    quietModules: number;
    roundedCard: boolean;
    ecLevel: QrEcLevel;
  }) => invoke<QrPreviewPayload>("generate_qr_preview", { req: params }),

  generateQrMatrix: (url: string, ecLevel: QrEcLevel = "m") =>
    invoke<QrBooleanMatrix>("generate_qr_matrix", { url, ecLevel }),

  saveRawPngCard: (pngBase64: string, destPath: string) =>
    invoke<string>("save_raw_png_card", { pngBase64, destPath }),

  printRawPngCard: (params: {
    pngBase64: string;
    label: string;
    printJob: PrintJobConfig;
  }) => invoke<PrintQueueJob>("print_raw_png_card", params),

  pickSavePngCardPath: async (defaultFileName: string): Promise<string | null> => {
    const selected = await save({
      title: "Save 300-DPI Event QR Card PNG",
      defaultPath: defaultFileName,
      filters: [{ name: "PNG Image (300 DPI)", extensions: ["png"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  saveOverlayPreset: (name: string, config: OverlayConfig) =>
    invoke<OverlayPresetMeta>("save_overlay_preset", { name, config }),

  listOverlayPresets: () =>
    invoke<OverlayPresetMeta[]>("list_overlay_presets"),

  loadOverlayPreset: (id: string) =>
    invoke<OverlayConfig>("load_overlay_preset", { id }),

  deleteOverlayPreset: (id: string) =>
    invoke<void>("delete_overlay_preset", { id }),

  pickPngFile: async (title: string): Promise<string | null> => {
    const selected = await open({
      title,
      multiple: false,
      directory: false,
      filters: [{ name: "Transparent PNG Overlay", extensions: ["png"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  // --- Feature 3: Direct Printing ---

  listPrinters: () => invoke<PrinterInfo[]>("list_printers"),

  analyzeLiveFrame: (
    bytesBase64: string,
    grade: GradeSpec,
    resetSmoothing = false
  ) =>
    invoke<LiveSceneAnalysisPayload>("analyze_live_frame", {
      bytesBase64,
      grade,
      resetSmoothing,
    }),

  detectFrameAutoRotation: (bytesBase64: string) =>
    invoke<number | null>("detect_frame_auto_rotation", { bytesBase64 }),

  listUsbCameras: () => invoke<UsbCameraDevice[]>("list_usb_cameras"),

  // --- Feature 4: Direct USB PTP Camera Tethering (Sony / Canon / Nikon / PTP) ---

  listTetherCameras: () => invoke<TetherCameraInfo[]>("list_tether_cameras"),

  connectTetherCamera: (request: ConnectTetherRequest) =>
    invoke<TetherSessionStatus>("connect_tether_camera", { request }),

  disconnectTetherCamera: () => invoke<void>("disconnect_tether_camera"),

  getTetherSessionStatus: () =>
    invoke<TetherSessionStatus>("get_tether_session_status"),

  startTetherLiveView: (
    onBinaryJpegFrame: (frame: ArrayBuffer | Uint8Array | number[]) => void
  ) => {
    const onFrame = new Channel<ArrayBuffer | Uint8Array | number[]>(
      onBinaryJpegFrame
    );
    return invoke<void>("start_tether_live_view", { onFrame });
  },

  stopTetherLiveView: () => invoke<void>("stop_tether_live_view"),

  triggerTetherShutter: () => invoke<void>("trigger_tether_shutter"),

  onTetherSessionError: (
    handler: (ev: TetherSessionErrorEvent) => void
  ): Promise<UnlistenFn> =>
    listen<TetherSessionErrorEvent>("tether-session-error", (e) =>
      handler(e.payload)
    ),

  onTetherOrientationChanged: (
    handler: (rotationDeg: number) => void
  ): Promise<UnlistenFn> =>
    listen<{ rotationDeg: number }>("tether-orientation-changed", (e) =>
      handler(e.payload.rotationDeg)
    ),

  processCameraSnapshot: (params: {
    bytesBase64: string;
    fileName: string;
    outputDir: string | null;
    autoSave: boolean;
    shotIndex: number;
    settings: LiveCaptureDynamicSettings;
    printOverride?: PrintJobConfig | null;
  }) =>
    invoke<SnapshotCaptureResult>("process_camera_snapshot", {
      request: {
        ...params,
        printOverride: params.printOverride ?? null,
      },
    }),

  printImage: (params: {
    alreadyRenderedPath?: string | null;
    sourcePath?: string | null;
    grade: GradeSpec;
    fineTune: FineTuneParams;
    overlay?: OverlayConfig | null;
    crop?: CropStraightenParams | null;
    printJob: PrintJobConfig;
    rotationDeg?: number;
    shotIndex?: number;
  }) =>
    invoke<PrintExecutionReport>("print_image", {
      request: {
        alreadyRenderedPath: params.alreadyRenderedPath ?? null,
        sourcePath: params.sourcePath ?? null,
        grade: params.grade,
        fineTune: params.fineTune,
        overlay: params.overlay ?? null,
        crop: params.crop ?? null,
        printJob: params.printJob,
        rotationDeg: params.rotationDeg ?? 0,
        shotIndex: params.shotIndex ?? 1,
      },
    }),

  generatePrintPreview: (params: {
    alreadyRenderedPath?: string | null;
    sourcePath?: string | null;
    grade: GradeSpec;
    fineTune: FineTuneParams;
    overlay?: OverlayConfig | null;
    crop?: CropStraightenParams | null;
    printJob: PrintJobConfig;
    rotationDeg?: number;
    shotIndex?: number;
  }) =>
    invoke<PrintPreviewPayload>("generate_print_preview", {
      request: {
        alreadyRenderedPath: params.alreadyRenderedPath ?? null,
        sourcePath: params.sourcePath ?? null,
        grade: params.grade,
        fineTune: params.fineTune,
        overlay: params.overlay ?? null,
        crop: params.crop ?? null,
        printJob: params.printJob,
        rotationDeg: params.rotationDeg ?? 0,
        shotIndex: params.shotIndex ?? 1,
      },
    }),

  getLastPrintPreview: (printJob: PrintJobConfig) =>
    invoke<PrintPreviewPayload>("get_last_print_preview", { printJob }),

  printExistingPreviewFile: (filePath: string, printJob: PrintJobConfig) =>
    invoke<PrintExecutionReport>("print_existing_preview_file", {
      filePath,
      printJob,
    }),

  openPrinterDriverProperties: (printerName: string) =>
    invoke<void>("open_printer_driver_properties", { printerName }),

  enqueuePrintJob: (params: {
    alreadyRenderedPath?: string | null;
    sourcePath?: string | null;
    grade: GradeSpec;
    fineTune: FineTuneParams;
    overlay?: OverlayConfig | null;
    crop?: CropStraightenParams | null;
    printJob: PrintJobConfig;
    rotationDeg?: number;
    shotIndex?: number;
  }) =>
    invoke<PrintQueueJob>("enqueue_print_job", {
      request: {
        alreadyRenderedPath: params.alreadyRenderedPath ?? null,
        sourcePath: params.sourcePath ?? null,
        grade: params.grade,
        fineTune: params.fineTune,
        overlay: params.overlay ?? null,
        crop: params.crop ?? null,
        printJob: params.printJob,
        rotationDeg: params.rotationDeg ?? 0,
        shotIndex: params.shotIndex ?? 1,
      },
    }),

  enqueueExistingPrintFile: (
    filePath: string,
    printJob: PrintJobConfig,
    label?: string | null
  ) =>
    invoke<PrintQueueJob>("enqueue_existing_print_file", {
      filePath,
      label: label ?? null,
      printJob,
    }),

  getPrintQueueSnapshot: () =>
    invoke<PrintQueueSnapshot>("get_print_queue_snapshot"),

  retryPrintJob: (jobId: string) =>
    invoke<PrintQueueJob>("retry_print_job", { jobId }),

  reprintCompletedJob: (jobId: string) =>
    invoke<PrintQueueJob>("reprint_completed_job", { jobId }),

  cancelPendingPrintJobs: (jobId?: string | null) =>
    invoke<number>("cancel_pending_print_jobs", { jobId: jobId ?? null }),

  clearCompletedPrintJobs: () =>
    invoke<number>("clear_completed_print_jobs"),

  updatePrinterPoolConfig: (config: PrinterPoolConfig) =>
    invoke<PrintQueueSnapshot>("update_printer_pool_config", { config }),

  listPrinterCalibrations: () =>
    invoke<PrinterCalibrationProfile[]>("list_printer_calibrations"),

  savePrinterCalibration: (profile: PrinterCalibrationProfile) =>
    invoke<PrinterCalibrationProfile>("save_printer_calibration", { profile }),

  setPrinterTrayCapacity: (
    printerName: string,
    capacity: number,
    refillNow = false
  ) =>
    invoke<PrinterCalibrationProfile>("set_printer_tray_capacity", {
      printerName,
      capacity: Math.max(0, Math.round(capacity)),
      refillNow,
    }),

  refillPrinterTray: (printerName: string) =>
    invoke<PrinterCalibrationProfile>("refill_printer_tray", { printerName }),

  composePhotoboothSheet: (params: {
    posePaths: string[];
    options: PhotoBoothSheetOptions;
    outputDir: string | null;
    shotIndex: number;
    settings: LiveCaptureDynamicSettings;
  }) =>
    invoke<ComposePhotoBoothResult>("compose_photobooth_sheet", {
      request: params,
    }),

  onPrintQueueUpdated: (
    handler: (snap: PrintQueueSnapshot) => void
  ): Promise<UnlistenFn> =>
    listen<PrintQueueSnapshot>("print-queue-updated", (e) =>
      handler(e.payload)
    ),

  onPrintJobCompleted: (
    handler: (ev: PrintJobCompletedEvent) => void
  ): Promise<UnlistenFn> =>
    listen<PrintJobCompletedEvent>("print-job-completed", (e) =>
      handler(e.payload)
    ),

  // --- Phase 12: Instant Guest Delivery (Google Drive v3, Offline Wi-Fi & Guest Live Wall) ---

  getGuestDeliveryStatus: () =>
    invoke<GuestDeliveryStatusPayload>("get_guest_delivery_status"),

  updateGuestDeliveryConfig: (config: GuestDeliveryConfig) =>
    invoke<GuestDeliveryStatusPayload>("update_guest_delivery_config", {
      config,
    }),

  startGDriveOAuth: (clientId: string, clientSecret: string) =>
    invoke<GDriveStatusSnapshot>("start_gdrive_oauth", {
      clientId,
      clientSecret,
    }),

  cancelGDriveOAuth: () => invoke<void>("cancel_gdrive_oauth"),

  disconnectGDrive: () => invoke<GDriveStatusSnapshot>("disconnect_gdrive"),

  ensureEventGDriveFolder: (sessionId: string, eventName: string) =>
    invoke<EventSession>("ensure_event_gdrive_folder", {
      sessionId,
      eventName,
    }),

  selectEventGDriveFolder: (sessionId: string, folderId: string) =>
    invoke<EventSession>("select_event_gdrive_folder", {
      sessionId,
      folderId,
    }),

  replenishGDriveIdPool: () =>
    invoke<number>("replenish_gdrive_id_pool"),

  retryGDriveUpload: (jobOrSourceKey: string) =>
    invoke<void>("retry_gdrive_upload", { jobOrSourceKey }),

  retryAllGDriveUploads: () =>
    invoke<number>("retry_all_gdrive_uploads"),

  openLiveWallWindow: () => invoke<boolean>("open_live_wall_window"),

  closeLiveWallWindow: () => invoke<void>("close_live_wall_window"),

  isLiveWallWindowOpen: () => invoke<boolean>("is_live_wall_window_open"),

  getLiveWallSnapshot: (logoPath?: string | null) =>
    invoke<LiveWallSnapshot>("get_live_wall_snapshot", {
      logoPath: logoPath ?? null,
    }),

  onGDriveStatusUpdated: (
    handler: (snap: GDriveStatusSnapshot) => void
  ): Promise<UnlistenFn> =>
    listen<GDriveStatusSnapshot>("gdrive-status-updated", (e) =>
      handler(e.payload)
    ),

  onLiveWallUpdate: (
    handler: (shot: LiveWallShotItem) => void
  ): Promise<UnlistenFn> =>
    listen<LiveWallShotItem>("live-wall-update", (e) => handler(e.payload)),

  onLiveWallConfigUpdated: (
    handler: (snap: LiveWallSnapshot) => void
  ): Promise<UnlistenFn> =>
    listen<LiveWallSnapshot>("live-wall-config-updated", (e) =>
      handler(e.payload)
    ),

  onLiveWallClosed: (handler: () => void): Promise<UnlistenFn> =>
    listen("live-wall-closed", () => handler()),

  onGDriveQrFallbackWarning: (
    handler: (msg: string) => void
  ): Promise<UnlistenFn> =>
    listen<string>("gdrive-qr-fallback-warning", (e) => handler(e.payload)),

  openExternalUrl: (url: string) => openPath(url),

  // --- Feature 5: Event Session Manager ---

  listEventSessions: () => invoke<EventSession[]>("list_event_sessions"),

  createEventSession: (request: CreateEventSessionRequest) =>
    invoke<EventSession>("create_event_session", { request }),

  loadEventSession: (id: string) =>
    invoke<EventSession>("load_event_session", { id }),

  updateEventSession: (session: EventSession) =>
    invoke<EventSession>("update_event_session", { session }),

  deleteEventSession: (id: string) =>
    invoke<void>("delete_event_session", { id }),

  resetLiveSessionRuntime: (
    nextShotCounter: number,
    clearActiveImage: boolean
  ) =>
    invoke<void>("reset_live_session_runtime", {
      nextShotCounter,
      clearActiveImage,
    }),

  // --- Feature 6: Imported .cube 3D LUTs & Custom Preset Library ---

  importCustomCubeLut: (path: string) =>
    invoke<CustomLutMeta>("import_custom_cube_lut", { path }),

  listCustomCubeLuts: () =>
    invoke<CustomLutMeta[]>("list_custom_cube_luts"),

  deleteCustomCubeLut: (id: string) =>
    invoke<void>("delete_custom_cube_lut", { id }),

  pickCubeFile: async (title: string): Promise<string | null> => {
    const selected = await open({
      title,
      multiple: false,
      directory: false,
      filters: [{ name: "3D LUT (.cube)", extensions: ["cube"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  listCustomPresets: () => invoke<CustomPreset[]>("list_custom_presets"),

  saveCustomPreset: (
    name: string,
    grade: EventGradePreset,
    fineTune: FineTuneParams
  ) =>
    invoke<CustomPreset>("save_custom_preset", {
      name,
      grade,
      fineTune,
    }),

  deleteCustomPreset: (id: string) =>
    invoke<void>("delete_custom_preset", { id }),

  // --- Shared Dialog & Drag-Drop Helpers ---

  onBatchProgress: (
    handler: (ev: BatchProgressEvent) => void
  ): Promise<UnlistenFn> =>
    listen<BatchProgressEvent>("batch-progress", (event) =>
      handler(event.payload)
    ),

  pickImageFile: async (title: string): Promise<string | null> => {
    const selected = await open({
      title,
      multiple: false,
      directory: false,
      filters: [
        {
          name: "Photos & Camera RAW",
          extensions: ALL_SUPPORTED_IMAGE_EXTENSIONS,
        },
      ],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickFolder: async (title: string): Promise<string | null> => {
    const selected = await open({
      title,
      multiple: false,
      directory: true,
    });
    return typeof selected === "string" ? selected : null;
  },

  pickSaveCubePath: async (defaultName: string): Promise<string | null> => {
    const selected = await save({
      title: "Export 33x33x33 3D LUT (.cube)",
      defaultPath: `${defaultName.replace(/[^a-zA-Z0-9_-]/g, "_")}.cube`,
      filters: [{ name: "3D LUT (.cube)", extensions: ["cube"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickSaveImagePath: async (defaultName: string): Promise<string | null> => {
    const base = defaultName.replace(/\.[^.]+$/, "");
    const selected = await save({
      title: "Save Graded Image",
      defaultPath: `${base}_graded.jpg`,
      filters: [
        { name: "JPEG Image", extensions: ["jpg", "jpeg"] },
        { name: "Lossless PNG", extensions: ["png"] },
        { name: "16-bit TIFF", extensions: ["tif", "tiff"] },
      ],
    });
    return typeof selected === "string" ? selected : null;
  },

  openFolderInExplorer: async (folderPath: string): Promise<void> => {
    await openPath(folderPath);
  },

  onNativeFileDrop: (
    onDrop: (paths: string[], x: number, y: number) => void,
    onHoverState?: (hovering: boolean) => void
  ): Promise<UnlistenFn> => {
    return getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === "over" || event.payload.type === "enter") {
        onHoverState?.(true);
      } else if (event.payload.type === "leave") {
        onHoverState?.(false);
      } else if (event.payload.type === "drop") {
        onHoverState?.(false);
        const pos = event.payload.position;
        onDrop(event.payload.paths, pos.x, pos.y);
      }
    });
  },
};
