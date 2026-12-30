import React, { useState } from "react";
import {
  BookmarkPlus,
  FileUp,
  Layers,
  RefreshCw,
  Sparkles,
  Trash2,
} from "lucide-react";
import type {
  AdaptiveProposal,
  AdaptiveStyle,
  AiVisionRefinement,
  CustomLutMeta,
  CustomPreset,
} from "../types/chroma";

interface AdaptiveTabProps {
  proposals: AdaptiveProposal[];
  selectedStyle: AdaptiveStyle;
  activeGradeMode: "adaptive" | "custom_lut";
  selectedCustomLutId: string | null;
  customLuts: CustomLutMeta[];
  customPresets: CustomPreset[];
  activePresetId: string | null;
  skinProtection: number;
  aiRefinement: AiVisionRefinement | null;
  busyAi: boolean;
  hasImage: boolean;
  hasApiKey: boolean;
  onSelectStyle: (
    style: AdaptiveStyle,
    recommendedSkin?: number,
    recommendedSharpness?: number
  ) => void;
  onSelectCustomLut: (lutId: string) => void;
  onImportCustomLut: () => void;
  onDeleteCustomLut: (lutId: string) => void;
  onApplyCustomPreset: (preset: CustomPreset) => void;
  onSaveCustomPreset: (name: string) => Promise<void>;
  onDeleteCustomPreset: (id: string) => void;
  onChangeSkinProtection: (val: number) => void;
  onRunAiVision: () => void;
  onOpenSettings: () => void;
}

const DEFAULT_CARDS: AdaptiveProposal[] = [
  {
    style: "auto_balance",
    title: "Auto Balance",
    subtitle: "Neutralize cast & stretch dynamic range",
    rationale:
      "Balances white point, neutralizes CIELAB color cast, and adds a clean S-curve.",
    recommendedSkinProtection: 70,
  },
  {
    style: "cinematic_complementary",
    title: "Cinematic Complementary",
    subtitle: "Teal/amber scene-adapted split-tone",
    rationale:
      "Steers shadows opposite the dominant scene key hue while protecting skin tones.",
    recommendedSkinProtection: 75,
  },
  {
    style: "film_emulation",
    title: "Film Emulation",
    subtitle: "Soft highlight shoulder & lifted matte toe",
    rationale:
      "Compresses bright highlights with warm halation and lifts deep blacks cleanly.",
    recommendedSkinProtection: 65,
  },
  {
    style: "moody_editorial",
    title: "Moody / Editorial",
    subtitle: "Selective chroma control & rich midtones",
    rationale:
      "Desaturates distracting secondary hues while preserving focal accents and skin.",
    recommendedSkinProtection: 75,
  },
];

export const AdaptiveTab: React.FC<AdaptiveTabProps> = ({
  proposals,
  selectedStyle,
  activeGradeMode,
  selectedCustomLutId,
  customLuts,
  customPresets,
  activePresetId,
  skinProtection,
  aiRefinement,
  busyAi,
  hasImage,
  hasApiKey,
  onSelectStyle,
  onSelectCustomLut,
  onImportCustomLut,
  onDeleteCustomLut,
  onApplyCustomPreset,
  onSaveCustomPreset,
  onDeleteCustomPreset,
  onChangeSkinProtection,
  onRunAiVision,
  onOpenSettings,
}) => {
  const [presetName, setPresetName] = useState("");
  const [savingPreset, setSavingPreset] = useState(false);

  const cards = proposals.length > 0 ? proposals : DEFAULT_CARDS;
  const activeCard =
    cards.find((c) => c.style === selectedStyle) ?? cards[0];
  const activeCustomLut = customLuts.find((l) => l.id === selectedCustomLutId);

  const handleSavePresetSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!presetName.trim()) return;
    setSavingPreset(true);
    try {
      await onSaveCustomPreset(presetName.trim());
      setPresetName("");
    } finally {
      setSavingPreset(false);
    }
  };

  return (
    <div className="p-2.5 space-y-2.5">
      {/* My Presets One-Click Library */}
      <div className="bg-[#232323] border border-[#333333] rounded p-2 space-y-2">
        <div className="flex items-center justify-between">
          <span className="text-[11px] font-semibold text-[#e5e5e5]">
            My Presets ({customPresets.length})
          </span>
          <span className="text-[9.5px] text-[#9c9c9c]">
            Grade + Fine-Tune + Skin + Sharp
          </span>
        </div>

        {customPresets.length > 0 ? (
          <div className="flex flex-wrap gap-1 max-h-[84px] overflow-y-auto">
            {customPresets.map((preset) => {
              const isSelected = activePresetId === preset.id;
              return (
                <div
                  key={preset.id}
                  className={`inline-flex items-center rounded border text-[10.5px] transition-colors ${
                    isSelected
                      ? "bg-[#2680eb]/22 border-[#2680eb] text-white"
                      : "bg-[#191919] border-[#353535] text-[#dcdcdc] hover:border-[#505050]"
                  }`}
                >
                  <button
                    type="button"
                    onClick={() => onApplyCustomPreset(preset)}
                    title={`Apply "${preset.name}"`}
                    className="px-2 py-0.5 font-medium truncate max-w-[148px] cursor-pointer"
                  >
                    {preset.name}
                  </button>
                  <button
                    type="button"
                    onClick={() => onDeleteCustomPreset(preset.id)}
                    title={`Delete preset "${preset.name}"`}
                    className="px-1 py-0.5 text-[#8f8f8f] hover:text-[#ff8f94] border-l border-[#2e2e2e] cursor-pointer"
                  >
                    <Trash2 className="w-2.5 h-2.5" />
                  </button>
                </div>
              );
            })}
          </div>
        ) : (
          <p className="text-[10px] text-[#9a9a9a] leading-snug">
            Save your active LUT/style, split-tone, skin smoothing, and
            sharpness into a reusable one-click preset.
          </p>
        )}

        <form
          onSubmit={handleSavePresetSubmit}
          className="flex items-center gap-1"
        >
          <input
            type="text"
            value={presetName}
            onChange={(e) => setPresetName(e.target.value)}
            placeholder="Save current look as preset..."
            className="flex-1 min-w-0 px-2 py-1 rounded bg-[#161616] border border-[#353535] text-[10.5px] text-[#ebebeb] placeholder-[#787878]"
          />
          <button
            type="submit"
            disabled={savingPreset || !presetName.trim()}
            className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#2b2b2b] hover:bg-[#383838] disabled:opacity-45 border border-[#424242] text-[10.5px] font-medium text-[#ebebeb] shrink-0 cursor-pointer"
          >
            <BookmarkPlus className="w-3 h-3 text-[#75b8ff]" />
            <span>Save</span>
          </button>
        </form>
      </div>

      {/* 2x2 Adaptive Style Selector */}
      <div className="grid grid-cols-2 gap-1.5">
        {cards.map((card) => {
          const active =
            activeGradeMode === "adaptive" && card.style === selectedStyle;
          return (
            <button
              key={card.style}
              type="button"
              onClick={() =>
                onSelectStyle(
                  card.style,
                  card.recommendedSkinProtection,
                  card.recommendedSharpness
                )
              }
              className={`text-left p-2 rounded border transition-colors cursor-pointer ${
                active
                  ? "bg-[#2680eb]/18 border-[#2680eb] text-white"
                  : "bg-[#242424] hover:bg-[#2d2d2d] border-[#353535] text-[#dcdcdc]"
              }`}
            >
              <div className="text-[11.5px] font-semibold leading-tight truncate">
                {card.title}
              </div>
              <div className="text-[10px] text-[#a5a5a5] mt-0.5 line-clamp-2 leading-snug">
                {card.subtitle}
              </div>
            </button>
          );
        })}
      </div>

      {/* Imported .cube 3D LUTs Library */}
      <div className="bg-[#232323] border border-[#333333] rounded p-2 space-y-1.5">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5 min-w-0">
            <Layers className="w-3.5 h-3.5 text-[#75b8ff] shrink-0" />
            <span className="text-[11px] font-semibold text-[#e5e5e5] truncate">
              Imported .cube LUTs ({customLuts.length})
            </span>
          </div>
          <button
            type="button"
            onClick={onImportCustomLut}
            className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#2b2b2b] hover:bg-[#383838] border border-[#424242] text-[10.5px] font-medium text-[#ebebeb] shrink-0 cursor-pointer"
          >
            <FileUp className="w-3 h-3 text-[#75b8ff]" />
            <span>Import .cube</span>
          </button>
        </div>

        {customLuts.length > 0 ? (
          <div className="space-y-1 max-h-[112px] overflow-y-auto">
            {customLuts.map((lut) => {
              const active =
                activeGradeMode === "custom_lut" &&
                selectedCustomLutId === lut.id;
              return (
                <div
                  key={lut.id}
                  className={`flex items-center justify-between gap-1.5 px-2 py-1 rounded border text-[11px] transition-colors ${
                    active
                      ? "bg-[#2680eb]/20 border-[#2680eb] text-white"
                      : "bg-[#181818] border-[#303030] text-[#dcdcdc] hover:border-[#484848]"
                  }`}
                >
                  <button
                    type="button"
                    onClick={() => onSelectCustomLut(lut.id)}
                    className="flex-1 min-w-0 flex items-center justify-between gap-2 text-left cursor-pointer"
                  >
                    <span className="truncate font-medium">{lut.name}</span>
                    <span className="px-1 rounded bg-[#282828] text-[9.5px] text-[#a8a8a8] tabular-nums shrink-0">
                      {lut.originalSize}³
                    </span>
                  </button>
                  <button
                    type="button"
                    onClick={() => onDeleteCustomLut(lut.id)}
                    title={`Remove "${lut.name}"`}
                    className="p-1 rounded hover:bg-[#382224] text-[#969696] hover:text-[#ff8f94] shrink-0 cursor-pointer"
                  >
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
              );
            })}
          </div>
        ) : (
          <p className="text-[10px] text-[#9a9a9a] leading-snug">
            Import any standard 17³, 33³, or 65³ .cube 3D LUT file to preview
            and batch-export in 32-bit float precision.
          </p>
        )}
      </div>

      {/* Active Proposal / Custom LUT Rationale */}
      <div className="px-2.5 py-1.5 rounded bg-[#1a1a1a] border border-[#2f2f2f] text-[10.5px] text-[#bbbbbb] leading-snug">
        {activeGradeMode === "custom_lut" && activeCustomLut
          ? `Active 3D LUT: "${activeCustomLut.name}" (${activeCustomLut.originalSize}×${activeCustomLut.originalSize}×${activeCustomLut.originalSize} resampled to 33³ internal pipeline).`
          : activeCard.rationale}
      </div>

      {/* Skin Tone Protection Slider */}
      <div className="bg-[#232323] border border-[#323232] rounded p-2 space-y-1">
        <div className="flex items-center justify-between text-[11px]">
          <span className="text-[#d4d4d4] font-medium">
            Skin Tone Protection
          </span>
          <span className="tabular-nums text-[#bdbdbd]">
            {Math.round(skinProtection)}%
          </span>
        </div>
        <input
          type="range"
          min={0}
          max={100}
          step={1}
          value={Math.round(skinProtection)}
          onChange={(e) => onChangeSkinProtection(Number(e.target.value))}
          onDoubleClick={() =>
            onChangeSkinProtection(
              activeGradeMode === "custom_lut"
                ? 25
                : activeCard.recommendedSkinProtection
            )
          }
          className="cb-slider"
        />
      </div>

      {/* Optional AI Vision Scene Refinement (100% offline by default) */}
      <div className="bg-[#212121] border border-[#323232] rounded p-2 flex items-center justify-between gap-2">
        <div className="min-w-0">
          <div className="text-[11px] font-medium text-[#dfdfdf] flex items-center gap-1">
            <Sparkles className="w-3 h-3 text-[#e68619] shrink-0" />
            <span className="truncate">
              {aiRefinement
                ? `AI Scene: ${aiRefinement.sceneType}`
                : "Offline Rust Engine Active"}
            </span>
          </div>
          <p className="text-[10px] text-[#9c9c9c] truncate mt-0.5">
            {aiRefinement
              ? aiRefinement.lightingSummary
              : hasApiKey
              ? "Optional Gemini scene context available"
              : "Add optional Gemini key in Settings for scene AI"}
          </p>
        </div>

        {hasApiKey ? (
          <button
            type="button"
            disabled={!hasImage || busyAi}
            onClick={onRunAiVision}
            className="flex items-center gap-1 px-2 py-1 rounded bg-[#2d2d2d] hover:bg-[#3a3a3a] disabled:opacity-45 border border-[#424242] text-[10.5px] text-[#e5e5e5] shrink-0 cursor-pointer"
          >
            {busyAi ? (
              <RefreshCw className="w-3 h-3 animate-spin" />
            ) : (
              <Sparkles className="w-3 h-3 text-[#e68619]" />
            )}
            <span>{aiRefinement ? "Re-scan" : "AI Refine"}</span>
          </button>
        ) : (
          <button
            type="button"
            onClick={onOpenSettings}
            className="px-2 py-1 rounded bg-[#2b2b2b] hover:bg-[#363636] border border-[#3c3c3c] text-[10.5px] text-[#c4c4c4] shrink-0 cursor-pointer"
          >
            Configure
          </button>
        )}
      </div>
    </div>
  );
};
