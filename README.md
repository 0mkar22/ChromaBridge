# ChromaBridge

**ChromaBridge** is a 100% standalone, cross-platform desktop photography & live-event workstation built with **Tauri v2 (Rust + React + TypeScript)** for image-adaptive color grading, CIELAB reference matching, live USB PTP / UVC camera tethering, dynamic PNG frame & QR overlays, hardware borderless photo printing, and parallel Camera RAW / JPEG batch processing on Windows and macOS.

---

## Key Capabilities

1. **Full-Screen 3-Zone Desktop Workstation & Event Session Manager (`session_manager.rs`)**
   - **3-Zone Workstation Layout (`1280×800`, resizable):**
     - **Top Bar:** Active Event Workspace switcher + **New Event** button, **Open Photo** / **Open Folder** actions, 4 mode tabs (`Edit`, `Reference Match`, `Live Capture`, `Batch`), and quick Print / Preferences triggers.
     - **Center Stage:** Zoomable (`Fit` to `400%`, `1:1` double-click sharpness check) and pannable 60 FPS WebGL2 Before/After split viewport + collapsible bottom filmstrip for Live Capture shots and opened folders.
     - **Right Inspector (`360px`):** Real-time RGB/Luma histogram & CIELAB diagnostics, mode controls, Overlay/Frame/QR panel, Fine-Tune & Split-Tone sliders, and standalone Save Photo / `.cube` 3D LUT / Direct Print actions.
   - **Event Session Workspaces (`<app_data_dir>/event_sessions.json`):** Create and switch named event sessions storing `outputFolder`, `hotFolder`, `activeGradePreset`, `fineTuneState`, `overlayPresetId`, `qrUrlTemplate`, `selectedPrinter`, and a live `printCount` counter — restoring an entire event setup in a single click.

2. **Real-Time 60 FPS WebGL2 3D LUT, Crop & Straighten, Skin Smoothing & Spatial USM Preview**
   - Rust computes a fast `17×17×17` base 3D LUT in `<3 ms` on mode/parameter changes while a WebGL2 `sampler3D` fragment shader evaluates non-destructive **Crop & Straighten** (`Free`, `Original`, `4×6`, `5×7`, `1:1`, `4:5`, `16:9`, `-15°..+15°` auto-scaled horizon straighten), trilinear LUT interpolation, global Intensity, Brightness, Contrast, Temperature, Tint, Split-Toning, Vibrance, **skin-masked edge-preserving bilateral Skin Smoothing**, post-LUT luminance Unsharp Mask sharpening, and an interactive Before/After split divider at 60 FPS.

3. **`.cube` 3D LUT Import, "My Presets" Library & Filmstrip Culling**
   - **`.cube` 3D LUT Importer (`lut_parser.rs` & `preset_manager.rs`):** Import standard `17³`, `33³`, or `65³` `.cube` 3D LUTs (respecting `DOMAIN_MIN` / `DOMAIN_MAX`) into `<app_data_dir>/custom_luts/` and bundle any look + Fine-Tune + Split Tone + Skin Smoothing + Sharpness into one-click **My Presets** across `Edit`, `Live Capture`, and `Batch`.
   - **Filmstrip Culling & Global Shortcuts (`ShortcutsModal.tsx`):** Per-photo **Star Rating (`1–5`)** and **Reject (`X`)** flags persisted in the active Event Session (`All`, `Rated 3+`, `Hide Rejected` filter pills), plus workstation shortcuts (`Space` Capture, `P` Print, `R` Rotate 90°, `\` Hold Before, `1–5` Rate, `X` Reject, `←/→` Navigate, `+/-/0` Zoom, `?` Shortcuts).

4. **Four Integrated Workstation Modes**
   - **Edit (Adaptive Auto-Grade):** Diagnostics-driven proposals (**Auto Balance**, **Cinematic Complementary**, **Film Emulation**, **Moody / Editorial**) tailored to dynamic range, perceptual brightness, Laplacian sharpness, CIELAB `a*`/`b*` illuminant cast, K-means++ dominant palette, and elliptical skin-tone protection. Works **100% offline** by default, with optional Gemini Vision scene refinement in Preferences.
   - **Reference Match:** Load any movie still or photo via drag-and-drop, file dialog, or `Ctrl+V` / `Cmd+V` clipboard paste. Uses closed-form **2×2 Monge-Kantorovich linear optimal transport** for `(a*, b*)` chrominance alignment, Gaussian-smoothed slope-clamped **CDF quantile matching** for `L*` contrast, **Skin Tone Protection** (`0–100%`), and locally pinned **Saved Reference Looks**.
   - **Live Capture (Direct USB PTP Tethering, UVC Feed & Hot Folder):**
     - **Direct USB PTP Camera Tethering (`src-tauri/src/tether/` + `TetherLiveView.tsx`):** Driverless USB tethering over standard USB via Windows Portable Devices raw MTP/PTP pass-through (`wpd_ptp.rs`) and optional `gphoto2` CLI on macOS/Linux, with protocol drivers for **Sony PC Remote**, **Canon EOS PTP**, **Nikon PTP**, and **Generic PTP**, continuous EMA-smoothed live lighting analysis, auto-rotation, and remote shutter release.
     - **UVC / HDMI Direct Camera Feed (`CameraFeedView.tsx` + `camera_devices.rs`):** 60 FPS UVC/capture-card live stream viewer with real-time WebGL2 3D LUT + Frame/Logo/QR preview and full-resolution **Capture Snapshot**.
     - **Hot Folder Watcher (`camera_watcher.rs`):** Watches any Wi-Fi/FTP hot folder or mounted `DCIM` card via `notify` with a write-completion stability guard, non-overwriting output filenames, and optional hands-free **Auto-Print**.
   - **Batch (`rawler` + `rayon`):** Pure-Rust decoding of **`CR2`, `CR3`, `NEF`, `ARW`, `DNG`** alongside `JPEG`, `PNG`, `WebP`, and `TIFF` (zero C++/LibRaw dependencies) with bounded `rayon` concurrency, embedded-JPEG fast filmstrip previews, and export to **Keep Original**, **JPEG (70–100)**, **Lossless PNG**, or **16-bit TIFF**.

4. **Post-LUT PNG Frame, Logo & Crisp Dynamic QR Overlay (`overlay_engine.rs`)**
   - Composites Landscape/Portrait transparent PNG frames, 9-anchor PNG logos, and razor-sharp integer nearest-neighbor QR stamps (`{filename}`, `{stem}`, `{index}`, `{date}`) *after* the 3D LUT so brand colors and QR scannability remain untouched, with optional `<Output>/Clean/` dual-save.

5. **Hardware Borderless Printing & In-App Print Preview (`print_manager.rs` + `PrintPreviewModal.tsx`)**
   - Silent Windows **WPF + `System.Printing.PrintTicket` (`PageBorderless.Borderless`)** and macOS **CUPS `lp`** borderless printing with embedded `sRGB IEC61966-2.1` ICC profiles, automatic photo media-type upgrade, and an in-app proportional paper sheet preview modal with `3mm` bleed guides and screen-vs-print compare toggle.

---

## Prerequisites

Because ChromaBridge uses **100% pure-Rust crates** (`image`, `rawler`, `rayon`, `walkdir`, `ureq`), no C++ image libraries (OpenCV, LibRaw, OpenSSL) are required.

- **Node.js** `v20+` and `npm`
- **Rust** `1.90+` (`rustup` stable toolchain)
- **Platform WebView prerequisites (standard Tauri v2):**
  - **Windows 10/11:** Microsoft Visual C++ Build Tools & WebView2 (preinstalled on Windows 10/11).
  - **macOS 11+:** Xcode Command Line Tools (`xcode-select --install`).

---

## Local Development

1. **Install dependencies:**
   ```bash
   npm install
   ```

2. **Run unit tests & type checks:**
   ```bash
   cd src-tauri
   cargo test
   cargo check
   cd ..

   npm run build
   ```

3. **Start ChromaBridge in live development mode:**
   ```bash
   npm run tauri dev
   ```

---

## Packaging Native Installers (`.msi` / `.exe` / `.dmg`)

```bash
npm run tauri build
```

Generated installers are written to `src-tauri/target/release/bundle/`:
- **Windows:** `msi/ChromaBridge_0.1.0_x64_en-US.msi` and `nsis/ChromaBridge_0.1.0_x64-setup.exe`
- **macOS:** `dmg/ChromaBridge_0.1.0_aarch64.dmg` (or `_x64.dmg`) and `macos/ChromaBridge.app`

---

## Project Layout

```text
├── src/
│   ├── App.tsx                         # 3-zone desktop workstation shell & Event Session state sync
│   ├── types/chroma.ts                 # Shared TypeScript IPC contracts
│   ├── lib/
│   │   ├── tauriClient.ts              # Typed Tauri v2 command & event wrappers
│   │   └── webglLutRenderer.ts         # WebGL2 3D LUT + fine-tune + spatial USM shader pipeline
│   └── components/
│       ├── TopToolbar.tsx              # Event Workspace switcher, Open Photo/Folder, Mode tabs, Print
│       ├── EventSessionModal.tsx       # New Event Workspace creation modal
│       ├── LutPreviewCanvas.tsx        # Zoom/Pan WebGL2 Before/After canvas & collapsible filmstrip
│       ├── TetherLiveView.tsx          # Binary IPC USB PTP EVF Live View, Auto Lighting & Remote Shutter
│       ├── CameraFeedView.tsx          # 60 FPS UVC / HDMI video stream LUT viewer & snapshot capture
│       ├── DiagnosticsStrip.tsx        # Overlaid RGB/Luma SVG histogram, LAB cast, 5-swatch palette
│       ├── AdaptiveTab.tsx             # 4 scene-adaptive styles + optional Gemini Vision refinement
│       ├── ReferenceTab.tsx            # CIELAB Reference Match controls, L* curve, Saved Looks strip
│       ├── BatchTab.tsx                # Folder/RAW filter, embedded-preview filmstrip, progress & summary
│       ├── LiveCaptureTab.tsx          # USB PTP + UVC selector, Hot Folder & live capture options
│       ├── OverlayPanel.tsx            # Landscape/Portrait PNG frames, 9-anchor logo & Dynamic QR config
│       ├── PrintModal.tsx              # Silent cross-platform print settings modal
│       ├── PrintPreviewModal.tsx       # In-app proportional paper sheet & 3mm bleed preview modal
│       ├── FineTunePanel.tsx           # Brightness, Sharpness, Temp, Tint, Contrast, Vibrance & Split-Tone
│       └── SettingsModal.tsx           # Optional Gemini key & RAW worker pool preferences
└── src-tauri/src/
    ├── session_manager.rs              # Atomic JSON Event Session CRUD (<app_data_dir>/event_sessions.json)
    ├── tether/                         # Driverless Windows WPD MTP/PTP pass-through, Sony/Canon/Nikon/Generic PTP & gphoto2
    ├── color_engine/                   # raw_decoder.rs, analyzer.rs, adaptive.rs, reference_match.rs, lut.rs, sharpen.rs
    ├── camera_watcher.rs               # Hot-folder watcher, write-stability guard & post-LUT grade/save pipeline
    ├── overlay_engine.rs               # Post-LUT PNG frame/logo alpha compositing & crisp integer QR generator
    ├── print_manager.rs                # Silent Windows WPF PrintTicket Borderless & macOS CUPS lp printing
    ├── batch_processor.rs              # Bounded rayon worker pool, 16-bit TIFF/JPEG/PNG export, cancel token
    ├── state.rs                        # Cached proxies, active tether session, ReferenceStats & settings
    └── commands.rs                     # Tauri v2 IPC command handlers
```
