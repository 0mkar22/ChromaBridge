import React, { useEffect, useState } from "react";
import { Loader2, X } from "lucide-react";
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

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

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
    <div
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      className="fixed inset-0 z-50 bg-black/72 backdrop-blur-[1.5px] flex items-center justify-center p-4"
    >
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-[390px] bg-[#222227] border border-[#3c3c45] rounded-xl shadow-[0_20px_48px_rgba(0,0,0,0.72)] overflow-hidden"
      >
        <div className="flex items-center justify-between px-4 py-3 bg-[#19191d] border-b border-[#303037]">
          <h2 className="text-[12.5px] font-semibold text-[#ebebef]">
            ChromaBridge Preferences
          </h2>
          <button
            type="button"
            onClick={onClose}
            title="Close (Esc)"
            className="p-1 rounded-md hover:bg-[#2f2f37] text-[#a8a8b2] hover:text-white cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>

        <div className="p-3.5 space-y-3.5 text-[11.5px]">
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
              className="w-full px-2.5 py-1.5 rounded bg-[#171717] border border-[#383838] text-[#ebebeb] placeholder-[#787878]"
            />
            <span className="text-[10.5px] text-[#a6a6a6] block leading-snug">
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
            <span className="text-[10.5px] text-[#a6a6a6] block leading-snug">
              Bounds simultaneous 32-bit float RAW developments so high-MP
              camera files never exhaust system RAM.
            </span>
          </label>
        </div>

        <div className="flex items-center justify-end gap-2 px-3.5 py-2.5 bg-[#1e1e1e] border-t border-[#333333]">
          <button
            type="button"
            onClick={onClose}
            className="px-3 py-1 rounded bg-[#2d2d2d] hover:bg-[#383838] text-[#d6d6d6] text-[11.5px] cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={saving}
            className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-50 text-white font-semibold text-[11.5px] cursor-pointer"
          >
            {saving && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
            <span>{saving ? "Saving..." : "Save"}</span>
          </button>
        </div>
      </form>
    </div>
  );
};
