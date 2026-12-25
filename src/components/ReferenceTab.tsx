import React, { useState } from "react";
import {
  BookmarkPlus,
  ClipboardPaste,
  FolderOpen,
  Trash2,
} from "lucide-react";
import type {
  ReferenceAnalysisPayload,
  SavedLookMeta,
} from "../types/chroma";

interface ReferenceTabProps {
  reference: ReferenceAnalysisPayload | null;
  savedLooks: SavedLookMeta[];
  colorMatch: number;
  toneMatch: number;
  skinProtection: number;
  onBrowseReference: () => void;
  onPasteReference: () => void;
  onChangeColorMatch: (v: number) => void;
  onChangeToneMatch: (v: number) => void;
  onChangeSkinProtection: (v: number) => void;
  onSaveLook: (name: string) => Promise<void>;
  onSelectSavedLook: (id: string) => void;
  onDeleteSavedLook: (id: string) => void;
}

function buildLumaCurvePath(points: number[], w: number, h: number): string {
  if (!points.length) return "";
  let d = "";
  for (let i = 0; i < points.length; i++) {
    const x = (i / Math.max(1, points.length - 1)) * w;
    const y = h - (Math.min(100, Math.max(0, points[i])) / 100) * (h - 4) - 2;
    d += `${i === 0 ? "M" : " L"} ${x.toFixed(1)} ${y.toFixed(1)}`;
  }
  return d;
}

export const ReferenceTab: React.FC<ReferenceTabProps> = ({
  reference,
  savedLooks,
  colorMatch,
  toneMatch,
  skinProtection,
  onBrowseReference,
  onPasteReference,
  onChangeColorMatch,
  onChangeToneMatch,
  onChangeSkinProtection,
  onSaveLook,
  onSelectSavedLook,
  onDeleteSavedLook,
}) => {
  const [lookName, setLookName] = useState("");
  const [savingLook, setSavingLook] = useState(false);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!reference) return;
    setSavingLook(true);
    try {
      await onSaveLook(lookName.trim() || reference.name);
      setLookName("");
    } finally {
      setSavingLook(false);
    }
  };

  return (
    <div className="p-2.5 space-y-2.5">
      {/* Reference Input / Preview Card */}
      <div
        id="cb-reference-dropzone"
        className="rounded border border-dashed border-[#444444] bg-[#1c1c1c] p-2"
      >
        {!reference ? (
          <div className="flex flex-col items-center text-center py-2.5 gap-1.5">
            <p className="text-[11.5px] font-medium text-[#e0e0e0]">
              Drop Reference Still or Paste (Ctrl+V)
            </p>
            <p className="text-[10px] text-[#9a9a9a]">
              Matches movie still or photo color harmony in CIELAB space
            </p>
            <div className="flex items-center gap-1.5 mt-1">
              <button
                type="button"
                onClick={onBrowseReference}
                className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#2b2b2b] hover:bg-[#383838] border border-[#424242] text-[10.5px] text-[#e5e5e5] cursor-pointer"
              >
                <FolderOpen className="w-3 h-3" />
                <span>Browse Still</span>
              </button>
              <button
                type="button"
                onClick={onPasteReference}
                className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#252525] hover:bg-[#323232] border border-[#3b3b3b] text-[10.5px] text-[#cfcfcf] cursor-pointer"
              >
                <ClipboardPaste className="w-3 h-3" />
                <span>Paste</span>
              </button>
            </div>
          </div>
        ) : (
          <div className="space-y-2">
            <div className="grid grid-cols-[96px_1fr] gap-2 items-center">
              <img
                src={reference.thumbDataUrl}
                alt={reference.name}
                className="w-24 h-16 object-cover rounded border border-[#353535] bg-[#121212]"
              />
              <div className="min-w-0 space-y-1.5">
                <div className="flex items-center justify-between gap-1">
                  <span className="text-[11px] font-semibold text-[#e6e6e6] truncate">
                    {reference.name}
                  </span>
                  <div className="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      onClick={onBrowseReference}
                      title="Load different reference file"
                      className="p-1 rounded bg-[#2b2b2b] hover:bg-[#383838] text-[#cfcfcf] cursor-pointer"
                    >
                      <FolderOpen className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      onClick={onPasteReference}
                      title="Paste reference image from clipboard"
                      className="p-1 rounded bg-[#2b2b2b] hover:bg-[#383838] text-[#cfcfcf] cursor-pointer"
                    >
                      <ClipboardPaste className="w-3 h-3" />
                    </button>
                  </div>
                </div>

                {/* Extracted 5-swatch palette + SVG L* curve */}
                <div className="grid grid-cols-[1fr_54px] gap-1.5 items-center">
                  <div className="flex items-center gap-1">
                    {reference.palette.map((sw, i) => (
                      <div
                        key={`${sw.hex}-${i}`}
                        title={`${sw.hex} (${Math.round(sw.weight * 100)}%)`}
                        style={{ backgroundColor: sw.hex }}
                        className="h-5 flex-1 rounded-xs border border-black/60 ring-1 ring-white/15"
                      />
                    ))}
                  </div>
                  <div
                    title="Extracted Reference Luminance (L*) Contrast Curve"
                    className="bg-[#131313] border border-[#2f2f2f] rounded px-0.5"
                  >
                    <svg viewBox="0 0 52 22" className="w-full h-[22px] block">
                      <line
                        x1="0"
                        y1="22"
                        x2="52"
                        y2="0"
                        stroke="#333333"
                        strokeWidth="0.7"
                        strokeDasharray="2 2"
                      />
                      <path
                        d={buildLumaCurvePath(
                          reference.lumaCurvePreview,
                          52,
                          22
                        )}
                        fill="none"
                        stroke="#6cb2ff"
                        strokeWidth="1.4"
                      />
                    </svg>
                  </div>
                </div>
              </div>
            </div>

            {/* Save Reference Look inline bar */}
            <form onSubmit={handleSave} className="flex items-center gap-1">
              <input
                type="text"
                value={lookName}
                onChange={(e) => setLookName(e.target.value)}
                placeholder={`Pin as "${reference.name}"...`}
                className="flex-1 min-w-0 px-2 py-1 rounded bg-[#141414] border border-[#343434] text-[10.5px] text-[#e5e5e5] placeholder-[#777777]"
              />
              <button
                type="submit"
                disabled={savingLook}
                className="flex items-center gap-1 px-2 py-1 rounded bg-[#2b2b2b] hover:bg-[#383838] border border-[#3f3f3f] text-[10.5px] text-[#e2e2e2] shrink-0 cursor-pointer"
              >
                <BookmarkPlus className="w-3 h-3 text-[#6cb2ff]" />
                <span>Save Look</span>
              </button>
            </form>
          </div>
        )}
      </div>

      {/* Dedicated Reference Transfer Sliders */}
      <div className="bg-[#232323] border border-[#323232] rounded p-2 space-y-1.5">
        <div className="space-y-0.5">
          <div className="flex items-center justify-between text-[11px]">
            <span className="text-[#d6d6d6]">Color Match (a*/b*)</span>
            <span className="tabular-nums text-[#bdbdbd]">
              {Math.round(colorMatch)}%
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={100}
            value={Math.round(colorMatch)}
            onChange={(e) => onChangeColorMatch(Number(e.target.value))}
            onDoubleClick={() => onChangeColorMatch(85)}
            className="cb-slider"
          />
        </div>

        <div className="space-y-0.5">
          <div className="flex items-center justify-between text-[11px]">
            <span className="text-[#d6d6d6]">Tone / Contrast Match (L*)</span>
            <span className="tabular-nums text-[#bdbdbd]">
              {Math.round(toneMatch)}%
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={100}
            value={Math.round(toneMatch)}
            onChange={(e) => onChangeToneMatch(Number(e.target.value))}
            onDoubleClick={() => onChangeToneMatch(55)}
            className="cb-slider"
          />
        </div>

        <div className="space-y-0.5">
          <div className="flex items-center justify-between text-[11px]">
            <span className="text-[#d6d6d6]">Skin Tone Protection</span>
            <span className="tabular-nums text-[#bdbdbd]">
              {Math.round(skinProtection)}%
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={100}
            value={Math.round(skinProtection)}
            onChange={(e) => onChangeSkinProtection(Number(e.target.value))}
            onDoubleClick={() => onChangeSkinProtection(75)}
            className="cb-slider"
          />
        </div>
      </div>

      {/* Saved Looks Strip */}
      {savedLooks.length > 0 && (
        <div className="space-y-1">
          <div className="text-[10.5px] font-medium text-[#b5b5b5]">
            Saved Reference Looks ({savedLooks.length})
          </div>
          <div className="flex items-center gap-1.5 overflow-x-auto pb-1">
            {savedLooks.map((look) => (
              <div
                key={look.id}
                className="relative group shrink-0 w-[86px] rounded bg-[#222222] border border-[#363636] hover:border-[#2680eb] overflow-hidden"
              >
                <button
                  type="button"
                  onClick={() => onSelectSavedLook(look.id)}
                  className="w-full text-left cursor-pointer block"
                >
                  <img
                    src={look.thumbDataUrl}
                    alt={look.name}
                    className="w-full h-11 object-cover block bg-[#151515]"
                  />
                  <div className="flex h-1.5 w-full">
                    {look.palette.slice(0, 5).map((sw, idx) => (
                      <span
                        key={idx}
                        style={{ backgroundColor: sw.hex }}
                        className="flex-1"
                      />
                    ))}
                  </div>
                  <div className="px-1.5 py-0.5 text-[10px] text-[#dcdcdc] truncate">
                    {look.name}
                  </div>
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onDeleteSavedLook(look.id);
                  }}
                  title="Delete Saved Look"
                  className="absolute top-1 right-1 p-0.5 rounded bg-black/75 text-[#d4d4d4] hover:text-[#ff6b6b] opacity-0 group-hover:opacity-100 transition-opacity cursor-pointer"
                >
                  <Trash2 className="w-2.5 h-2.5" />
                </button>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};
