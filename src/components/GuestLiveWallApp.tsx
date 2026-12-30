import React, { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Aperture,
  Maximize2,
  Minimize2,
  QrCode,
  Sparkles,
  X,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  LiveWallConfig,
  LiveWallShotItem,
  LiveWallSnapshot,
} from "../types/chroma";

export const GuestLiveWallApp: React.FC = () => {
  const [config, setConfig] = useState<LiveWallConfig>({
    eventTitle: "",
    showLogoBadge: true,
    showQrCard: true,
    idleSlideshowTimeoutSec: 20,
    slideshowIntervalSec: 6,
  });
  const [eventTitle, setEventTitle] = useState<string>("ChromaBridge Live Wall");
  const [logoDataUrl, setLogoDataUrl] = useState<string | null>(null);
  const [slideshowPool, setSlideshowPool] = useState<LiveWallShotItem[]>([]);

  // Dual-slot smooth crossfade state (`slotA` and `slotB` alternate active layer)
  const [slotA, setSlotA] = useState<LiveWallShotItem | null>(null);
  const [slotB, setSlotB] = useState<LiveWallShotItem | null>(null);
  const [activeSlot, setActiveSlot] = useState<"A" | "B">("A");
  const [inSlideshowMode, setInSlideshowMode] = useState<boolean>(false);

  const [isFullscreen, setIsFullscreen] = useState<boolean>(false);
  const [controlsVisible, setControlsVisible] = useState<boolean>(true);

  const lastLiveArrivalMsRef = useRef<number>(Date.now());
  const slideshowCursorRef = useRef<number>(0);
  const activeSlotRef = useRef<"A" | "B">("A");
  activeSlotRef.current = activeSlot;

  const crossfadeToShot = useCallback((shot: LiveWallShotItem) => {
    if (activeSlotRef.current === "A") {
      setSlotB(shot);
      setActiveSlot("B");
      activeSlotRef.current = "B";
    } else {
      setSlotA(shot);
      setActiveSlot("A");
      activeSlotRef.current = "A";
    }
  }, []);

  const applyWallSnapshot = useCallback(
    (snap: LiveWallSnapshot, updateDisplayed = false) => {
      setConfig(snap.config);
      setEventTitle(snap.effectiveEventTitle || "ChromaBridge Live Wall");
      setLogoDataUrl(snap.logoDataUrl);
      setSlideshowPool(snap.slideshowPool);
      if (updateDisplayed && snap.latestShot) {
        setSlotA(snap.latestShot);
        setActiveSlot("A");
        activeSlotRef.current = "A";
      }
    },
    []
  );

  // Initial load + subscribe to `live-wall-update` & `live-wall-config-updated`
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    chromaApi
      .getLiveWallSnapshot()
      .then((snap) => {
        if (!disposed) applyWallSnapshot(snap, true);
      })
      .catch(() => {});

    const win = getCurrentWindow();
    win
      .isFullscreen()
      .then((fs) => {
        if (!disposed) setIsFullscreen(fs);
      })
      .catch(() => {});

    chromaApi
      .onLiveWallUpdate((shot) => {
        if (disposed) return;
        lastLiveArrivalMsRef.current = Date.now();
        setInSlideshowMode(false);
        crossfadeToShot(shot);
        setSlideshowPool((prev) => {
          const filtered = prev.filter((p) => p.photoId !== shot.photoId);
          return [shot, ...filtered].slice(0, 36);
        });
      })
      .then((u) => {
        if (disposed) u();
        else unlisteners.push(u);
      })
      .catch(() => {});

    chromaApi
      .onLiveWallConfigUpdated((snap) => {
        if (!disposed) applyWallSnapshot(snap, false);
      })
      .then((u) => {
        if (disposed) u();
        else unlisteners.push(u);
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisteners.forEach((fn) => fn());
    };
  }, [applyWallSnapshot, crossfadeToShot]);

  // Idle Slideshow Timer: activates when no new shot has arrived for 20+ seconds (configurable)
  useEffect(() => {
    const idleTimeoutMs =
      Math.max(10, config.idleSlideshowTimeoutSec || 20) * 1000;
    const cycleIntervalMs =
      Math.max(3, config.slideshowIntervalSec || 6) * 1000;

    const ticker = window.setInterval(() => {
      if (slideshowPool.length < 2) return;
      const idleElapsed = Date.now() - lastLiveArrivalMsRef.current;
      if (idleElapsed < idleTimeoutMs) return;

      setInSlideshowMode(true);
      slideshowCursorRef.current =
        (slideshowCursorRef.current + 1) % slideshowPool.length;
      const candidate = slideshowPool[slideshowCursorRef.current];
      if (candidate) {
        crossfadeToShot(candidate);
      }
    }, cycleIntervalMs);

    return () => window.clearInterval(ticker);
  }, [
    config.idleSlideshowTimeoutSec,
    config.slideshowIntervalSec,
    slideshowPool,
    crossfadeToShot,
  ]);

  const toggleFullscreen = useCallback(async () => {
    try {
      const win = getCurrentWindow();
      const cur = await win.isFullscreen();
      await win.setFullscreen(!cur);
      setIsFullscreen(!cur);
    } catch {
      // Ignore fullscreen platform error
    }
  }, []);

  const closeWall = useCallback(async () => {
    try {
      await getCurrentWindow().close();
    } catch {
      await chromaApi.closeLiveWallWindow().catch(() => {});
    }
  }, []);

  // Keyboard shortcuts: F11 toggles fullscreen, Escape exits fullscreen
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "F11") {
        e.preventDefault();
        void toggleFullscreen();
      } else if (e.key === "Escape" && isFullscreen) {
        e.preventDefault();
        void toggleFullscreen();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isFullscreen, toggleFullscreen]);

  // Auto-hide hover chrome after 2.4s of pointer inactivity so TV/projector stays pure
  useEffect(() => {
    let hideTimer = window.setTimeout(() => setControlsVisible(false), 2400);
    const onMove = () => {
      setControlsVisible(true);
      window.clearTimeout(hideTimer);
      hideTimer = window.setTimeout(() => setControlsVisible(false), 2400);
    };
    window.addEventListener("mousemove", onMove);
    return () => {
      window.clearTimeout(hideTimer);
      window.removeEventListener("mousemove", onMove);
    };
  }, []);

  const handleDragSurface = (e: React.MouseEvent) => {
    if (isFullscreen) return;
    if ((e.target as HTMLElement).closest("button")) return;
    getCurrentWindow().startDragging().catch(() => {});
  };

  const currentShot = activeSlot === "A" ? slotA : slotB;

  return (
    <div
      onMouseDown={handleDragSurface}
      onDoubleClick={() => void toggleFullscreen()}
      className="relative w-screen h-screen bg-[#0b0b0b] text-white overflow-hidden select-none"
    >
      {/* Ambient Soft Backdrop Derived from Active Photo */}
      {currentShot && (
        <img
          src={currentShot.imageDataUrl}
          alt=""
          aria-hidden="true"
          className="absolute inset-0 w-full h-full object-cover opacity-20 blur-3xl scale-110 pointer-events-none transition-all duration-700"
        />
      )}

      {/* Dual-Buffer Crossfade Photo Layers */}
      <div className="absolute inset-0 flex items-center justify-center p-6 sm:p-10">
        {slotA && (
          <img
            src={slotA.imageDataUrl}
            alt={slotA.fileName}
            className={`absolute max-w-[94vw] max-h-[90vh] object-contain rounded-lg shadow-[0_24px_68px_rgba(0,0,0,0.85)] transition-opacity duration-700 ease-out ${
              activeSlot === "A" ? "opacity-100" : "opacity-0"
            }`}
          />
        )}
        {slotB && (
          <img
            src={slotB.imageDataUrl}
            alt={slotB.fileName}
            className={`absolute max-w-[94vw] max-h-[90vh] object-contain rounded-lg shadow-[0_24px_68px_rgba(0,0,0,0.85)] transition-opacity duration-700 ease-out ${
              activeSlot === "B" ? "opacity-100" : "opacity-0"
            }`}
          />
        )}

        {!slotA && !slotB && (
          <div className="flex flex-col items-center text-center max-w-md px-6 space-y-3">
            <div className="w-14 h-14 rounded-2xl bg-[#2680eb]/20 border border-[#2680eb]/50 flex items-center justify-center text-[#84bfff]">
              <Aperture className="w-7 h-7" />
            </div>
            <h1 className="text-2xl font-semibold tracking-tight text-[#f4f4f4]">
              {eventTitle}
            </h1>
            <p className="text-sm text-[#a6a6a6]">
              Waiting for the next live shot. Newly graded photos appear here
              automatically — drag this window to a TV or press F11 for
              fullscreen.
            </p>
          </div>
        )}
      </div>

      {/* Top-Left Event Title & Logo Badge */}
      <div className="absolute top-5 left-6 z-20 flex items-center gap-3 px-4 py-2.5 rounded-xl bg-[#111111]/82 border border-white/12 shadow-[0_12px_32px_rgba(0,0,0,0.65)] pointer-events-none">
        {config.showLogoBadge && logoDataUrl ? (
          <img
            src={logoDataUrl}
            alt="Event Logo"
            className="h-8 w-auto max-w-[120px] object-contain shrink-0"
          />
        ) : (
          <Aperture className="w-5 h-5 text-[#75b8ff] shrink-0" />
        )}
        <div className="min-w-0">
          <div className="text-[15px] font-semibold text-white leading-tight truncate max-w-[360px]">
            {eventTitle}
          </div>
          {currentShot && (
            <div className="flex items-center gap-1.5 text-[11px] text-[#b8b8b8] tabular-nums mt-0.5">
              {inSlideshowMode ? (
                <>
                  <Sparkles className="w-3 h-3 text-[#f5be7d]" />
                  <span>Event Highlights</span>
                </>
              ) : (
                <span>Live Shot #{String(currentShot.shotIndex).padStart(3, "0")}</span>
              )}
            </div>
          )}
        </div>
      </div>

      {/* Bottom-Right Scannable Corner QR Card */}
      {config.showQrCard && currentShot?.qrDataUrl && (
        <div className="absolute bottom-6 right-6 z-20 flex items-center gap-3.5 p-3 rounded-2xl bg-[#121212]/90 border border-white/15 shadow-[0_18px_48px_rgba(0,0,0,0.8)] pointer-events-none">
          <div className="w-28 h-28 sm:w-32 sm:h-32 rounded-lg bg-white p-1 shrink-0">
            <img
              src={currentShot.qrDataUrl}
              alt="Scan to download photo"
              className="w-full h-full object-contain [image-rendering:pixelated]"
            />
          </div>
          <div className="pr-2 space-y-1 max-w-[148px]">
            <div className="inline-flex items-center gap-1 text-[11px] font-semibold text-[#89f0c2]">
              <QrCode className="w-3.5 h-3.5" />
              <span>Instant Download</span>
            </div>
            <div className="text-[14px] font-semibold text-white leading-snug">
              Scan with Phone Camera
            </div>
            <div className="text-[11px] text-[#b0b0b0] tabular-nums">
              Shot #{String(currentShot.shotIndex).padStart(3, "0")}
            </div>
          </div>
        </div>
      )}

      {/* Auto-Hiding Window Controls (Fullscreen F11 & Close) */}
      <div
        className={`absolute top-5 right-6 z-30 flex items-center gap-2 transition-opacity duration-300 ${
          controlsVisible ? "opacity-100" : "opacity-0 pointer-events-none"
        }`}
      >
        <button
          type="button"
          onClick={() => void toggleFullscreen()}
          title="Toggle Fullscreen (F11)"
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[#181818]/90 hover:bg-[#282828] border border-white/15 text-[12px] font-medium text-[#ebebeb] shadow-[0_8px_24px_rgba(0,0,0,0.6)] cursor-pointer"
        >
          {isFullscreen ? (
            <>
              <Minimize2 className="w-3.5 h-3.5" />
              <span>Exit Fullscreen (F11)</span>
            </>
          ) : (
            <>
              <Maximize2 className="w-3.5 h-3.5" />
              <span>Fullscreen (F11)</span>
            </>
          )}
        </button>

        <button
          type="button"
          onClick={() => void closeWall()}
          title="Close Guest Live Wall"
          className="p-2 rounded-lg bg-[#2a1719]/90 hover:bg-[#452024] border border-[#7c373e] text-[#ffc2c6] shadow-[0_8px_24px_rgba(0,0,0,0.6)] cursor-pointer"
        >
          <X className="w-4 h-4" />
        </button>
      </div>
    </div>
  );
};
