import React, { useState } from "react";
import { X } from "lucide-react";
import type { AppSettings } from "../types/chroma";

interface SettingsModalProps {
  settings: AppSettings;
  onSave: (next: AppSettings) => Promise<void>;
  onClose: () => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  settings,
  onSave,
  onClose,
}) => {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [saving, setSaving] = useState(false);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      await onSave(draft);
      onClose();
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-3">
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-[340px] bg-[#242424] border border-[#3e3e3e] rounded-md shadow-xl overflow-hidden"
      >
        <div className="flex items-center justify-between px-3 py-2 bg-[#1e1e1e] border-b border-[#333333]">
          <h2 className="text-[12px] font-semibold text-[#ebebeb]">
            ChromaBridge Preferences
          </h2>
          <button
            type="button"
            onClick={onClose}
            className="p-1 rounded hover:bg-[#333333] text-[#a8a8a8] cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>

        <div className="p-3 space-y-3 text-[11px]">
          <label className="block space-y-1">
            <span className="text-[#dcdcdc] font-medium block">
              Optional Gemini API Key (AI Scene Vision)
            </span>
            <input
              type="password"
              value={draft.geminiApiKey}
              onChange={(e) =>
                setDraft({ ...draft, geminiApiKey: e.target.value })
              }
              placeholder="AIza... (leave blank for 100% offline mode)"
              className="w-full px-2 py-1.5 rounded bg-[#171717] border border-[#383838] text-[#ebebeb] placeholder-[#737373]"
            />
            <span className="text-[10px] text-[#9a9a9a] block leading-snug">
              Stored locally on disk. ChromaBridge works 100% offline using its
              Rust color engine when left empty.
            </span>
          </label>

          <label className="block space-y-1">
            <div className="flex items-center justify-between">
              <span className="text-[#dcdcdc] font-medium">
                Parallel RAW Batch Threads
              </span>
              <span className="tabular-nums text-[#6cb2ff] font-medium">
                {draft.rawConcurrency} workers
              </span>
            </div>
            <input
              type="range"
              min={1}
              max={12}
              step={1}
              value={draft.rawConcurrency}
              onChange={(e) =>
                setDraft({ ...draft, rawConcurrency: Number(e.target.value) })
              }
              className="cb-slider"
            />
            <span className="text-[10px] text-[#9a9a9a] block leading-snug">
              Bounds simultaneous 32-bit float RAW developments so high-MP
              camera files never exhaust system RAM.
            </span>
          </label>

          <label className="flex items-start gap-2 pt-1 cursor-pointer">
            <input
              type="checkbox"
              checked={draft.includeNativePsLayers}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  includeNativePsLayers: e.target.checked,
                })
              }
              className="mt-0.5 accent-[#2680eb]"
            />
            <span className="text-[#d4d4d4] leading-snug">
              Append editable native Photoshop{" "}
              <strong className="font-medium text-white">
                Curves + Color Balance + Vibrance
              </strong>{" "}
              tweak layers inside the ChromaBridge group alongside the 33×33×33
              3D LUT
            </span>
          </label>
        </div>

        <div className="flex items-center justify-end gap-1.5 px-3 py-2 bg-[#1e1e1e] border-t border-[#333333]">
          <button
            type="button"
            onClick={onClose}
            className="px-2.5 py-1 rounded bg-[#2d2d2d] hover:bg-[#383838] text-[#d6d6d6] text-[11px] cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={saving}
            className="px-3 py-1 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white font-medium text-[11px] cursor-pointer"
          >
            {saving ? "Saving..." : "Save"}
          </button>
        </div>
      </form>
    </div>
  );
};
