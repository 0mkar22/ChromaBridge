# ChromaBridge

**ChromaBridge** is a lightweight, cross-platform desktop companion app built with **Tauri v2 (Rust + React + TypeScript)** for universal image-adaptive color grading, CIELAB reference matching, and memory-safe parallel Camera RAW / JPEG batch processing alongside **all versions of Adobe Photoshop (CS6 through the latest CC releases on Windows and macOS)** — or completely standalone when Photoshop is closed.

---

## Key Capabilities

1. **Universal Photoshop Bridge (CS6 – CC 2026+, Zero UXP/CEP Lock-in)**
   - **Windows (`win.rs`):** Detects active `Photoshop.exe` instances and executes ES3-compatible `.jsx` ExtendScript via `cscript.exe //NoLogo` (`CREATE_NO_WINDOW`) against `Photoshop.Application` COM with zero console flashes and no accidental launching when Photoshop is closed.
   - **macOS (`mac.rs`):** Targets the active `Adobe Photoshop*` process version-agnostically via `osascript` and `System Events`.
   - **Non-Destructive Layer Stack (`apply_grade.jsx`):** Bakes your active grade into a **33×33×33 `.cube` 3D LUT**, embeds the binary LUT data (`LUT3DFileData`) inside a Photoshop **Color Lookup** adjustment layer so your `.psd` stays self-contained, wraps everything inside a single `ChromaBridge - [Grade Name]` group at the top of the layer stack with **Group Opacity linked to the Intensity slider**, and records a single undo step (`suspendHistory`). Automatically falls back to approximated `Curves` + `Color Balance` + `Vibrance` adjustment layers if `Color Lookup` is unavailable (e.g., CMYK mode), and optionally appends editable native fine-tune layers when enabled in Preferences.

2. **Real-Time 60 FPS WebGL2 3D LUT Split Preview**
   - Rust computes a fast `17×17×17` base 3D LUT in `<3 ms` on mode/parameter changes while a WebGL2 `sampler3D` fragment shader evaluates trilinear LUT interpolation, global Intensity, Temperature, Tint, Contrast, Split-Toning, Vibrance, and an interactive Before/After split divider at 60 FPS with zero JavaScript CPU pixel loops.

3. **Four Workspace Modes + Event Overlay & Direct Printing**
   - **Adaptive Grade:** Diagnostics-driven proposals (**Auto Balance**, **Cinematic Complementary**, **Film Emulation**, **Moody / Editorial**) tailored to your image's dynamic range, CIELAB `a*`/`b*` illuminant cast, K-means++ dominant palette, and elliptical skin-tone mask. Works **100% offline** by default, with optional Gemini Vision scene refinement in Preferences.
   - **Reference Match:** Load any movie still or photo via drag-and-drop, file dialog, or `Ctrl+V` / `Cmd+V` clipboard paste. Uses closed-form **2×2 Monge-Kantorovich linear optimal transport** for `(a*, b*)` chrominance alignment, Gaussian-smoothed slope-clamped **CDF quantile matching** for `L*` contrast, and **Skin Tone Protection** (`0–100%`), plus locally pinned **Saved Reference Looks**.
   - **Batch & Camera RAW (`rawler` + `rayon`):** Pure-Rust decoding of **`CR2`, `CR3`, `NEF`, `ARW`, `DNG`** alongside `JPEG`, `PNG`, `WebP`, and `TIFF` (zero C++/LibRaw system dependencies). Uses embedded RAW JPEG previews for instant filmstrip scanning, develops full RAW sensor data into `f32` sRGB buffers before applying 33×33×33 trilinear LUT interpolation, bounds RAW worker concurrency (`rayon::ThreadPool`) to protect system RAM, respects EXIF orientation, skips corrupt files without aborting, and exports to **Keep Original**, **JPEG (70–100)**, **Lossless PNG**, or **16-bit TIFF** into `<Source>/ChromaBridge_Graded`.
   - **Live Camera Tethering, Live View & Auto-Import ("Live Cam" Tab):**
     - **Direct USB PTP Camera Tethering (`src-tauri/src/tether/` + `TetherLiveView.tsx`):** Driverless Imaging Edge / EOS Utility–style USB tethering over standard USB (zero vendor C++ SDKs and zero Zadig/WinUSB driver hacks). Uses native Windows Portable Devices raw MTP/PTP pass-through (`wpd_ptp.rs` via `IPortableDevice` + `WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_*`) and optional `gphoto2` CLI bridge on macOS/Linux, with dedicated protocol drivers for **Sony PC Remote** (`vendor_sony.rs`), **Canon EOS PTP** (`vendor_canon.rs`), **Nikon PTP** (`vendor_nikon.rs`), and **Generic PTP** (`vendor_generic.rs`). Follows a strict **Select Save Folder → Auto-Detect USB Camera (2s hot-plug) → Live View EVF Stream (15–30 FPS over raw binary Tauri `Channel<InvokeResponseBody::Raw>`) → Physical or In-App Remote Shutter Auto-Import** pipeline with `1×`/`2×` focus zoom, `3×3` grid, real-time WebGL2 3D LUT + Frame/QR preview, and automatic Live View pause/resume around full-res RAW/JPEG downloads.
     - **UVC / HDMI Direct Camera Feed (`CameraFeedView.tsx` + `camera_devices.rs`):** Unified UVC/capture-card video stream viewer supporting `Auto`, `1080p`, and `720p` stream presets, real-time 60 FPS WebGL2 3D LUT + Frame/Logo/QR live preview, overlay-safe horizontal mirror, Rule-of-Thirds grid, full-resolution **Capture Snapshot**, and guaranteed `MediaStreamTrack` release.
     - **Collapsible Hot Folder Watcher (`camera_watcher.rs`):** Watches any Wi-Fi/FTP hot folder or auto-detected `DCIM` card via `notify` with a 400 ms write-completion stability guard, non-overwriting output filenames, and optional hands-free **Auto-Print**.
   - **Custom PNG Frame, Logo & Dynamic QR Code Overlay (`overlay_engine.rs`):** Post-LUT compositing of Landscape/Portrait transparent PNG frames, 9-anchor PNG logos, and crisp integer nearest-neighbor QR stamps (`qrcode` crate) supporting `{filename}`, `{stem}`, `{index}`, and `{date}` tokens, quiet-zone backing cards, `<Output>/Clean/` dual-save, Saved Event Presets, and pixel-identical live preview on the "After" side of the split slider.
   - **Direct Silent Printing (`print_manager.rs`):** Toolbar **Print** modal and Live Filmstrip quick-print buttons supporting `4×6`, `5×7`, `6×8`, `A4`, `Letter`, `Fill / Borderless` vs `Fit`, `Auto` aspect orientation, and `1–10` copies via silent `.NET` `PrintDocument` (`CREATE_NO_WINDOW`) on Windows and CUPS `lp` on macOS.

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
   # Run pure-Rust color engine, LUT, RAW fault-tolerance, and parallel batch tests
   cd src-tauri
   cargo test
   cargo check
   cd ..

   # Build TypeScript + Vite frontend bundle
   npm run build
   ```

3. **Start ChromaBridge in live development mode:**
   ```bash
   npm run tauri dev
   ```

---

## Packaging Native Installers (`.msi` / `.exe` / `.dmg`)

Build optimized release binaries and platform installers:

```bash
npm run tauri build
```

Generated installers are written to `src-tauri/target/release/bundle/`:
- **Windows:**
  - `src-tauri/target/release/bundle/msi/ChromaBridge_0.1.0_x64_en-US.msi`
  - `src-tauri/target/release/bundle/nsis/ChromaBridge_0.1.0_x64-setup.exe`
- **macOS:**
  - `src-tauri/target/release/bundle/dmg/ChromaBridge_0.1.0_aarch64.dmg` (or `_x64.dmg`)
  - `src-tauri/target/release/bundle/macos/ChromaBridge.app`

> **macOS Automation Note:** The first time you click **Grab Canvas** or **Apply to Photoshop** on macOS, macOS will prompt to allow ChromaBridge to control Adobe Photoshop (*System Settings → Privacy & Security → Automation*). Click **Allow**.

---

## Project Layout

```text
├── src/
│   ├── App.tsx                         # Main 3-tab companion shell, clipboard paste & native file drop routing
│   ├── types/chroma.ts                 # Shared TypeScript IPC contracts
│   ├── lib/
│   │   ├── tauriClient.ts              # Typed Tauri v2 command & event wrappers
│   │   └── webglLutRenderer.ts         # WebGL2 3D LUT + real-time fine-tune shader pipeline
│   └── components/
│       ├── TopToolbar.tsx              # Photoshop status pill, Grab Canvas, Open RAW/Photo, Print, Pin
│       ├── LutPreviewCanvas.tsx        # 60 FPS Before/After split canvas, overlays & Live Filmstrip
│       ├── TetherLiveView.tsx          # Binary IPC USB PTP EVF Live View, 1x/2x Focus Zoom & Remote Shutter
│       ├── CameraFeedView.tsx          # 60 FPS UVC / HDMI video stream LUT viewer & snapshot capture
│       ├── DiagnosticsStrip.tsx        # Overlaid RGB/Luma SVG histogram, LAB cast, 5-swatch palette, skin %
│       ├── AdaptiveTab.tsx             # 4 scene-adaptive styles + optional Gemini Vision refinement
│       ├── ReferenceTab.tsx            # Reference match controls, L* curve, Saved Reference Looks strip
│       ├── BatchTab.tsx                # Folder/RAW filter, embedded-preview filmstrip, progress & summary
│       ├── LiveCaptureTab.tsx          # Folder-first gate, 2s hot-plug USB PTP + UVC selector & Hot Folder
│       ├── OverlayPanel.tsx            # Landscape/Portrait PNG frames, 9-anchor logo & Dynamic QR config
│       ├── PrintModal.tsx              # Silent cross-platform print settings modal
│       ├── FineTunePanel.tsx           # Temperature, Tint, Contrast, Vibrance & Shadow/Highlight split-tone
│       └── SettingsModal.tsx           # Optional Gemini key, RAW thread limit & native PS layer preferences
└── src-tauri/src/
    ├── tether/                         # Driverless Windows WPD MTP/PTP pass-through, Sony/Canon/Nikon/Generic PTP & gphoto2
    ├── photoshop_bridge/               # win.rs (COM cscript), mac.rs (osascript), ES3 CS6+ .jsx scripts
    ├── color_engine/                   # raw_decoder.rs, analyzer.rs, adaptive.rs, reference_match.rs, lut.rs
    ├── camera_watcher.rs               # Hot-folder watcher, write-stability guard & post-LUT grade/save pipeline
    ├── overlay_engine.rs               # Post-LUT PNG frame/logo alpha compositing & crisp integer QR generator
    ├── print_manager.rs                # Silent Windows .NET PrintDocument & macOS CUPS lp printing
    ├── batch_processor.rs              # Bounded rayon worker pool, 16-bit TIFF/JPEG/PNG export, cancel token
    ├── state.rs                        # Cached proxies, active tether session, ReferenceStats & settings
    └── commands.rs                     # Tauri v2 IPC command handlers
```
