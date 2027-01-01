import React, { useState } from "react";
import { ChevronDown, ChevronUp, RotateCcw, Sliders } from "lucide-react";
import { DEFAULT_FINE_TUNE, type FineTuneParams } from "../types/chroma";

interface FineTunePanelProps {
  fineTune: FineTuneParams;
  onChange: (next: FineTuneParams) => void;
}

interface SliderRowProps {
  label: string;
  value: number;
  min: number;
  max: number;
  defaultValue: number;
  unit?: string;
  onChange: (val: number) => void;
}

const SliderRow: React.FC<SliderRowProps> = ({
  label,
  value,
  min,
  max,
  defaultValue,
  unit = "",
  onChange,
}) => (
  <div className="grid grid-cols-[76px_1fr_38px] items-center gap-2">
    <span className="text-[11px] text-[#c2c2c2] truncate">{label}</span>
    <input
      type="range"
      min={min}
      max={max}
      step={1}
      value={Math.round(value)}
      onChange={(e) => onChange(Number(e.target.value))}
      onDoubleClick={() => onChange(defaultValue)}
      title="Double-click to reset slider"
      className="cb-slider"
    />
    <span className="text-[10.5px] text-right text-[#b5b5b5] tabular-nums">
      {value > 0 && min < 0 ? `+${Math.round(value)}` : Math.round(value)}
      {unit}
    </span>
  </div>
);

export const FineTunePanel: React.FC<FineTunePanelProps> = ({
  fineTune,
  onChange,
}) => {
  const [open, setOpen] = useState(false);

  const isModified =
    fineTune.temperature !== 0 ||
    fineTune.tint !== 0 ||
    (fineTune.brightness ?? 0) !== 0 ||
    fineTune.contrast !== 0 ||
    fineTune.vibrance !== 0 ||
    (fineTune.skinSmoothing ?? 0) !== 0 ||
    (fineTune.sharpness ?? 0) !== 0 ||
    fineTune.shadowSat !== 0 ||
    fineTune.highlightSat !== 0;

  const handleResetOffsets = (e: React.MouseEvent) => {
    e.stopPropagation();
    onChange({
      ...DEFAULT_FINE_TUNE,
      intensity: fineTune.intensity,
    });
  };

  return (
    <section className="bg-[#222222] border-t border-[#333333] shrink-0">
      <div
        role="button"
        tabIndex={0}
        onClick={() => setOpen((o) => !o)}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") setOpen((o) => !o);
        }}
        className="w-full flex items-center justify-between px-2.5 py-1.5 hover:bg-[#2a2a2a] transition-colors cursor-pointer"
      >
        <div className="flex items-center gap-1.5">
          <Sliders className="w-3.5 h-3.5 text-[#a8a8a8]" />
          <span className="text-[11px] font-medium text-[#dfdfdf]">
            Fine-Tune & Split Tone
          </span>
          {isModified && (
            <span className="px-1.5 py-0.2 rounded bg-[#2680eb]/22 border border-[#2680eb]/55 text-[9.5px] font-medium text-[#8cc2ff]">
              Active
            </span>
          )}
        </div>
        <div className="flex items-center gap-1.5">
          {isModified && (
            <button
              type="button"
              onClick={handleResetOffsets}
              title="Reset fine-tune offsets"
              className="flex items-center gap-0.5 px-1.5 py-0.5 rounded bg-[#2f2f2f] hover:bg-[#3c3c3c] text-[10px] text-[#cfcfcf] cursor-pointer"
            >
              <RotateCcw className="w-2.5 h-2.5" />
              <span>Reset</span>
            </button>
          )}
          {open ? (
            <ChevronDown className="w-3.5 h-3.5 text-[#909090]" />
          ) : (
            <ChevronUp className="w-3.5 h-3.5 text-[#909090]" />
          )}
        </div>
      </div>

      {open && (
        <div className="px-2.5 pb-2.5 pt-1 space-y-1.5 bg-[#1d1d1d] border-t border-[#2d2d2d]">
          <SliderRow
            label="Temperature"
            value={fineTune.temperature}
            min={-100}
            max={100}
            defaultValue={0}
            onChange={(v) => onChange({ ...fineTune, temperature: v })}
          />
          <SliderRow
            label="Tint"
            value={fineTune.tint}
            min={-100}
            max={100}
            defaultValue={0}
            onChange={(v) => onChange({ ...fineTune, tint: v })}
          />
          <SliderRow
            label="Brightness"
            value={fineTune.brightness ?? 0}
            min={-100}
            max={100}
            defaultValue={0}
            onChange={(v) => onChange({ ...fineTune, brightness: v })}
          />
          <SliderRow
            label="Contrast"
            value={fineTune.contrast}
            min={-100}
            max={100}
            defaultValue={0}
            onChange={(v) => onChange({ ...fineTune, contrast: v })}
          />
          <SliderRow
            label="Vibrance"
            value={fineTune.vibrance}
            min={-100}
            max={100}
            defaultValue={0}
            onChange={(v) => onChange({ ...fineTune, vibrance: v })}
          />
          <SliderRow
            label="Skin Smooth"
            value={fineTune.skinSmoothing ?? 0}
            min={0}
            max={100}
            defaultValue={0}
            onChange={(v) => onChange({ ...fineTune, skinSmoothing: v })}
          />
          <SliderRow
            label="Sharpness"
            value={fineTune.sharpness ?? 0}
            min={0}
            max={100}
            defaultValue={0}
            onChange={(v) => onChange({ ...fineTune, sharpness: v })}
          />

          <div className="pt-1 border-t border-[#2c2c2c] grid grid-cols-2 gap-2">
            <div className="space-y-1 bg-[#232323] p-1.5 rounded border border-[#303030]">
              <div className="flex items-center justify-between text-[10px]">
                <span className="text-[#bdbdbd] font-medium">Shadows Tint</span>
                <span
                  className="w-2.5 h-2.5 rounded-full border border-white/25"
                  style={{
                    backgroundColor: `hsl(${fineTune.shadowHue}, 70%, 52%)`,
                  }}
                />
              </div>
              <input
                type="range"
                min={0}
                max={360}
                value={Math.round(fineTune.shadowHue)}
                onChange={(e) =>
                  onChange({ ...fineTune, shadowHue: Number(e.target.value) })
                }
                title={`Shadow Hue: ${Math.round(fineTune.shadowHue)}°`}
                className="cb-slider"
              />
              <div className="flex items-center gap-1.5">
                <input
                  type="range"
                  min={0}
                  max={100}
                  value={Math.round(fineTune.shadowSat)}
                  onChange={(e) =>
                    onChange({ ...fineTune, shadowSat: Number(e.target.value) })
                  }
                  onDoubleClick={() => onChange({ ...fineTune, shadowSat: 0 })}
                  className="cb-slider"
                />
                <span className="text-[10px] text-[#a8a8a8] tabular-nums w-7 text-right">
                  {Math.round(fineTune.shadowSat)}%
                </span>
              </div>
            </div>

            <div className="space-y-1 bg-[#232323] p-1.5 rounded border border-[#303030]">
              <div className="flex items-center justify-between text-[10px]">
                <span className="text-[#bdbdbd] font-medium">Highlights</span>
                <span
                  className="w-2.5 h-2.5 rounded-full border border-white/25"
                  style={{
                    backgroundColor: `hsl(${fineTune.highlightHue}, 70%, 58%)`,
                  }}
                />
              </div>
              <input
                type="range"
                min={0}
                max={360}
                value={Math.round(fineTune.highlightHue)}
                onChange={(e) =>
                  onChange({
                    ...fineTune,
                    highlightHue: Number(e.target.value),
                  })
                }
                title={`Highlight Hue: ${Math.round(fineTune.highlightHue)}°`}
                className="cb-slider"
              />
              <div className="flex items-center gap-1.5">
                <input
                  type="range"
                  min={0}
                  max={100}
                  value={Math.round(fineTune.highlightSat)}
                  onChange={(e) =>
                    onChange({
                      ...fineTune,
                      highlightSat: Number(e.target.value),
                    })
                  }
                  onDoubleClick={() =>
                    onChange({ ...fineTune, highlightSat: 0 })
                  }
                  className="cb-slider"
                />
                <span className="text-[10px] text-[#a8a8a8] tabular-nums w-7 text-right">
                  {Math.round(fineTune.highlightSat)}%
                </span>
              </div>
            </div>
          </div>
        </div>
      )}
    </section>
  );
};
