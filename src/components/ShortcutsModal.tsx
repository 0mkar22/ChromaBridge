import React, { useEffect } from "react";
import { Keyboard, X } from "lucide-react";

interface ShortcutsModalProps {
  onClose: () => void;
}

const SHORTCUT_GROUPS: Array<{
  heading: string;
  items: Array<{ keys: string[]; action: string }>;
}> = [
  {
    heading: "Capture, Print & Transform",
    items: [
      { keys: ["Space"], action: "Capture Snapshot / Trigger Remote Shutter" },
      { keys: ["P"], action: "Print Active Photo" },
      { keys: ["R"], action: "Rotate 90° Clockwise" },
      { keys: ["\\"], action: "Hold to View Original (Before)" },
    ],
  },
  {
    heading: "Filmstrip Culling & Navigation",
    items: [
      { keys: ["1", "–", "5"], action: "Set Star Rating (press again to clear)" },
      { keys: ["X"], action: "Reject / Unreject Active Photo" },
      { keys: ["←", "→"], action: "Previous / Next Photo in Filmstrip" },
    ],
  },
  {
    heading: "Viewport Zoom & Help",
    items: [
      { keys: ["+"], action: "Zoom In on Active Photo" },
      { keys: ["-"], action: "Zoom Out on Active Photo" },
      { keys: ["0"], action: "Reset Zoom & Pan to Fit" },
      { keys: ["?"], action: "Toggle Keyboard Shortcuts Cheat-Sheet" },
    ],
  },
];

export const ShortcutsModal: React.FC<ShortcutsModalProps> = ({ onClose }) => {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  return (
    <div
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      className="fixed inset-0 z-50 bg-black/72 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-[424px] bg-[#222227] border border-[#3c3c45] rounded-xl shadow-[0_22px_52px_rgba(0,0,0,0.74)] overflow-hidden">
        <div className="flex items-center justify-between px-4 py-2.5 bg-[#1b1b1b] border-b border-[#323232]">
          <div className="flex items-center gap-2">
            <Keyboard className="w-4 h-4 text-[#75b8ff]" />
            <h2 className="text-[12.5px] font-semibold text-[#f0f0f0]">
              Keyboard Shortcuts
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close shortcuts guide"
            className="p-1 rounded hover:bg-[#303030] text-[#a8a8a8] hover:text-white cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3.5 text-[11.5px]">
          {SHORTCUT_GROUPS.map((group) => (
            <div key={group.heading} className="space-y-1.5">
              <div className="text-[11px] font-semibold text-[#9ecbff]">
                {group.heading}
              </div>
              <div className="space-y-1 bg-[#191919] border border-[#2f2f2f] rounded p-2">
                {group.items.map((item) => (
                  <div
                    key={item.action}
                    className="flex items-center justify-between gap-3 py-0.5"
                  >
                    <span className="text-[#dcdcdc]">{item.action}</span>
                    <div className="flex items-center gap-1 shrink-0">
                      {item.keys.map((k, idx) =>
                        k === "–" ? (
                          <span key={idx} className="text-[#8e8e8e] text-[10px]">
                            –
                          </span>
                        ) : (
                          <kbd
                            key={idx}
                            className="px-1.5 py-0.5 min-w-[22px] text-center rounded bg-[#2a2a2a] border border-[#454545] text-[10.5px] font-semibold text-[#f0f0f0] tabular-nums shadow-[0_1px_0_rgba(0,0,0,0.6)]"
                          >
                            {k}
                          </kbd>
                        )
                      )}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          ))}
          <p className="text-[10.5px] text-[#9e9e9e] leading-snug">
            Shortcuts pause automatically while typing inside text inputs.
          </p>
        </div>
      </div>
    </div>
  );
};
