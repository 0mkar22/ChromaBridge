import React, { useState } from "react";
import { ChevronDown, ChevronUp } from "lucide-react";
import type { ImageDiagnostics } from "../types/chroma";

interface DiagnosticsStripProps {
  diagnostics: ImageDiagnostics | null;
}

function buildHistogramPath(bins: number[], width: number, height: number): string {
  if (!bins.length) return "";
  const maxVal = Math.max(...bins, 1);
  const step = width / (bins.length - 1);
  let d = `M 0 ${height}`;
  for (let i = 0; i < bins.length; i++) {
    const x = i * step;
    const norm = Math.pow(bins[i] / maxVal, 0.65); // gamma-scaled for dark/shadow visibility
    const y = height - norm * (height - 3);
    d += ` L ${x.toFixed(1)} ${y.toFixed(1)}`;
  }
  d += ` L ${width} ${height} Z`;
  return d;
}

export const DiagnosticsStrip: React.FC<DiagnosticsStripProps> = ({
  diagnostics,
}) => {
  const [collapsed, setCollapsed] = useState(false);
  const [copiedHex, setCopiedHex] = useState<string | null>(null);

  if (!diagnostics) return null;

  const w = 122;
  const h = 42;
  const pathL = buildHistogramPath(diagnostics.histogramLuma, w, h);
  const pathR = buildHistogramPath(diagnostics.histogramR, w, h);
  const pathG = buildHistogramPath(diagnostics.histogramG, w, h);
  const pathB = buildHistogramPath(diagnostics.histogramB, w, h);

  const handleCopyHex = (hex: string) => {
    navigator.clipboard?.writeText(hex).catch(() => {});
    setCopiedHex(hex);
    setTimeout(() => setCopiedHex(null), 1100);
  };

  return (
    <section className="bg-[#202020] border-b border-[#333333] shrink-0">
      <button
        type="button"
        onClick={() => setCollapsed((c) => !c)}
        className="w-full flex items-center justify-between px-2.5 py-1 text-[11px] text-[#cfcfcf] hover:bg-[#282828] transition-colors cursor-pointer"
      >
        <div className="flex items-center gap-2 min-w-0">
          <span className="font-medium text-[#e0e0e0]">Diagnostics</span>
          <span className="text-[#9e9e9e] truncate">
            {diagnostics.castDescription}
          </span>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          <span className="tabular-nums text-[10.5px] text-[#a8a8a8]">
            {diagnostics.dynamicRangeStops.toFixed(1)} EV
          </span>
          {collapsed ? (
            <ChevronDown className="w-3.5 h-3.5 text-[#8f8f8f]" />
          ) : (
            <ChevronUp className="w-3.5 h-3.5 text-[#8f8f8f]" />
          )}
        </div>
      </button>

      {!collapsed && (
        <div className="px-2.5 pb-2 pt-0.5 grid grid-cols-[124px_1fr] gap-2.5 items-center">
          {/* Overlaid RGB + Luminance SVG Histogram */}
          <div className="bg-[#141414] border border-[#303030] rounded p-0.5">
            <svg
              viewBox={`0 0 ${w} ${h}`}
              className="w-full h-[42px] block overflow-hidden"
            >
              <path d={pathR} fill="rgba(235, 80, 80, 0.28)" />
              <path d={pathG} fill="rgba(75, 210, 125, 0.26)" />
              <path d={pathB} fill="rgba(70, 145, 245, 0.30)" />
              <path
                d={pathL}
                fill="rgba(235, 235, 235, 0.22)"
                stroke="rgba(235, 235, 235, 0.65)"
                strokeWidth="0.8"
              />
            </svg>
          </div>

          {/* Readouts + K-Means 5-Swatch Dominant Palette */}
          <div className="flex flex-col gap-1.5 min-w-0">
            <div className="grid grid-cols-5 gap-1 text-[10px] text-[#c6c6c6] tabular-nums">
              <div
                title="Mean perceptual luminance L* (0–100)"
                className="bg-[#181818] px-1 py-0.5 rounded border border-[#2c2c2c] truncate"
              >
                <span className="text-[#969696]">Bri </span>
                <span>
                  {Math.round(
                    diagnostics.brightnessScore ?? diagnostics.meanLuma
                  )}
                </span>
              </div>
              <div
                title={`Edge acutance score (Noise est: ${Math.round(
                  diagnostics.noiseEstimate ?? 0
                )})`}
                className="bg-[#181818] px-1 py-0.5 rounded border border-[#2c2c2c] truncate"
              >
                <span className="text-[#969696]">Shp </span>
                <span>{Math.round(diagnostics.sharpnessScore ?? 50)}</span>
              </div>
              <div
                title="Shadow clipping percentage"
                className="bg-[#181818] px-1 py-0.5 rounded border border-[#2c2c2c] truncate"
              >
                <span className="text-[#969696]">Shd </span>
                <span>{diagnostics.shadowClipPct.toFixed(1)}%</span>
              </div>
              <div
                title="Highlight clipping percentage"
                className="bg-[#181818] px-1 py-0.5 rounded border border-[#2c2c2c] truncate"
              >
                <span className="text-[#969696]">Hi </span>
                <span>{diagnostics.highlightClipPct.toFixed(1)}%</span>
              </div>
              <div
                title="Detected skin-tone area"
                className="bg-[#181818] px-1 py-0.5 rounded border border-[#2c2c2c] truncate"
              >
                <span className="text-[#969696]">Skin </span>
                <span>{diagnostics.skinPixelPct.toFixed(0)}%</span>
              </div>
            </div>

            <div className="flex items-center justify-between gap-1.5">
              <div className="flex items-center gap-1 flex-1">
                {diagnostics.dominantPalette.map((sw, idx) => (
                  <button
                    key={`${sw.hex}-${idx}`}
                    type="button"
                    onClick={() => handleCopyHex(sw.hex)}
                    title={`${sw.hex} (${Math.round(sw.weight * 100)}%) — click to copy`}
                    style={{ backgroundColor: sw.hex }}
                    className="h-4 flex-1 rounded-xs border border-black/50 ring-1 ring-white/15 cursor-pointer hover:scale-105 transition-transform"
                  />
                ))}
              </div>
              <span className="text-[10px] text-[#9e9e9e] tabular-nums shrink-0">
                {copiedHex
                  ? copiedHex
                  : `a*${diagnostics.neutralCastA >= 0 ? "+" : ""}${diagnostics.neutralCastA.toFixed(0)} b*${diagnostics.neutralCastB >= 0 ? "+" : ""}${diagnostics.neutralCastB.toFixed(0)}`}
              </span>
            </div>
          </div>
        </div>
      )}
    </section>
  );
};
