import React from "react";
import { RefreshCw, Sparkles } from "lucide-react";
import type {
  AdaptiveProposal,
  AdaptiveStyle,
  AiVisionRefinement,
} from "../types/chroma";

interface AdaptiveTabProps {
  proposals: AdaptiveProposal[];
  selectedStyle: AdaptiveStyle;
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
  skinProtection,
  aiRefinement,
  busyAi,
  hasImage,
  hasApiKey,
  onSelectStyle,
  onChangeSkinProtection,
  onRunAiVision,
  onOpenSettings,
}) => {
  const cards = proposals.length > 0 ? proposals : DEFAULT_CARDS;
  const activeCard =
    cards.find((c) => c.style === selectedStyle) ?? cards[0];

  return (
    <div className="p-2.5 space-y-2.5">
      {/* 2x2 Adaptive Style Selector */}
      <div className="grid grid-cols-2 gap-1.5">
        {cards.map((card) => {
          const active = card.style === selectedStyle;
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

      {/* Active Proposal Diagnostic Rationale */}
      <div className="px-2.5 py-1.5 rounded bg-[#1a1a1a] border border-[#2f2f2f] text-[10.5px] text-[#bbbbbb] leading-snug">
        {activeCard.rationale}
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
            onChangeSkinProtection(activeCard.recommendedSkinProtection)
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
