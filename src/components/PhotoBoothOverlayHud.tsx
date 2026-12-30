import React from "react";
import { Camera, LayoutGrid, Loader2, X } from "lucide-react";
import type { PhotoBoothLayoutKind } from "../types/chroma";

interface CapturedBoothPose {
  sourcePath: string;
  thumbDataUrl: string;
}

interface PhotoBoothOverlayHudProps {
  active: boolean;
  layout: PhotoBoothLayoutKind;
  requiredPoses: number;
  capturedPoses: CapturedBoothPose[];
  secondsLeft: number | null;
  flashActive: boolean;
  assembling: boolean;
  onAbort: () => void;
}

const LAYOUT_SHORT_NAMES: Record<PhotoBoothLayoutKind, string> = {
  single_shot: "Single Shot 4×6",
  two_up: "2-Up 4×6",
  four_up_grid: "4-Up Grid 4×6",
  double_strip_3: "Double Strip 2×6 × 2 (3 Poses)",
  double_strip: "Double Strip 2×6 × 2 (4 Poses)",
};

export const PhotoBoothOverlayHud: React.FC<PhotoBoothOverlayHudProps> = ({
  active,
  layout,
  requiredPoses,
  capturedPoses,
  secondsLeft,
  flashActive,
  assembling,
  onAbort,
}) => {
  if (!active) return null;

  const currentPoseNum = Math.min(requiredPoses, capturedPoses.length + 1);

  return (
    <div className="pointer-events-none absolute inset-0 z-30 flex flex-col justify-between p-4 select-none">
      {/* Shutter Flash Effect */}
      {flashActive && (
        <div className="absolute inset-0 bg-white/80 transition-opacity duration-150 pointer-events-none" />
      )}

      {/* Top Booth Progress Strip */}
      <div className="flex items-center justify-between gap-3">
        <div className="pointer-events-auto inline-flex items-center gap-2 px-3 py-1.5 rounded-full bg-[#151515]/92 border border-[#3f3f3f] shadow-[0_6px_20px_rgba(0,0,0,0.6)]">
          <LayoutGrid className="w-3.5 h-3.5 text-[#75b8ff] shrink-0" />
          <span className="text-[12px] font-semibold text-white">
            Photo Booth · {LAYOUT_SHORT_NAMES[layout]}
          </span>
          <span className="px-2 py-0.5 rounded-full bg-[#2680eb] text-white text-[11px] font-semibold tabular-nums">
            {assembling
              ? "Compositing 300 DPI Sheet..."
              : `Pose ${currentPoseNum} of ${requiredPoses}`}
          </span>
        </div>

        <button
          type="button"
          disabled={assembling}
          onClick={onAbort}
          className="pointer-events-auto inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-[#361b1e]/92 hover:bg-[#492327] disabled:opacity-45 border border-[#7c3940] text-[#ffc4c8] text-[11.5px] font-semibold shadow-[0_6px_20px_rgba(0,0,0,0.6)] cursor-pointer"
        >
          <X className="w-3.5 h-3.5" />
          <span>Cancel Booth</span>
        </button>
      </div>

      {/* Center Countdown / Capturing / Assembling Readout */}
      <div className="flex items-center justify-center">
        {assembling ? (
          <div className="px-6 py-4 rounded-xl bg-[#141414]/92 border border-[#3f3f3f] shadow-[0_14px_40px_rgba(0,0,0,0.75)] flex items-center gap-3">
            <Loader2 className="w-6 h-6 text-[#75b8ff] animate-spin shrink-0" />
            <div>
              <p className="text-[14px] font-semibold text-white">
                Grading & Assembling 300 DPI 4×6 Sheet
              </p>
              <p className="text-[11.5px] text-[#bdbdbd]">
                Applying per-slot color grade, booth frame & QR stamp...
              </p>
            </div>
          </div>
        ) : secondsLeft !== null && secondsLeft > 0 ? (
          <div className="w-32 h-32 rounded-full bg-[#121212]/86 border-2 border-[#75b8ff] shadow-[0_16px_44px_rgba(0,0,0,0.78)] flex flex-col items-center justify-center">
            <span className="text-[56px] leading-none font-bold text-white tabular-nums">
              {secondsLeft}
            </span>
            <span className="text-[11px] font-medium text-[#b9d8ff] mt-1 tabular-nums">
              Pose {currentPoseNum}/{requiredPoses}
            </span>
          </div>
        ) : (
          <div className="px-5 py-3 rounded-full bg-[#141414]/90 border border-[#444444] shadow-[0_12px_32px_rgba(0,0,0,0.72)] flex items-center gap-2.5">
            <Camera className="w-5 h-5 text-[#89f0c2] animate-pulse" />
            <span className="text-[13.5px] font-semibold text-white">
              Capturing Pose {currentPoseNum}...
            </span>
          </div>
        )}
      </div>

      {/* Bottom Mini Slot Filmstrip */}
      <div className="flex items-center justify-center mb-14">
        <div className="inline-flex items-center gap-2 px-3 py-2 rounded-lg bg-[#141414]/92 border border-[#3a3a3a] shadow-[0_10px_28px_rgba(0,0,0,0.7)]">
          {Array.from({ length: requiredPoses }).map((_, idx) => {
            const pose = capturedPoses[idx];
            const isCurrent = idx === capturedPoses.length && !assembling;
            return (
              <div
                key={idx}
                className={`w-14 h-16 rounded overflow-hidden border flex items-center justify-center tabular-nums text-[11px] font-semibold ${
                  pose
                    ? "border-[#2d9d78] bg-[#101010]"
                    : isCurrent
                    ? "border-[#75b8ff] bg-[#1b2838] text-[#bad9ff]"
                    : "border-[#323232] bg-[#1a1a1a] text-[#7c7c7c]"
                }`}
              >
                {pose ? (
                  <img
                    src={pose.thumbDataUrl}
                    alt={`Pose ${idx + 1}`}
                    className="w-full h-full object-cover"
                  />
                ) : (
                  <span>#{idx + 1}</span>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
};
