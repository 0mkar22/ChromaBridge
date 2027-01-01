import React, { useEffect, useState } from "react";
import {
  Calendar,
  FolderOpen,
  Loader2,
  Printer,
  QrCode,
  Sparkles,
  X,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  AdaptiveStyle,
  CreateEventSessionRequest,
  CustomLutMeta,
  EventGradePreset,
  FineTuneParams,
  OverlayPresetMeta,
  PrinterInfo,
  SavedLookMeta,
} from "../types/chroma";

interface EventSessionModalProps {
  defaultOutputFolder: string;
  defaultHotFolder: string;
  defaultGradePreset: EventGradePreset;
  defaultFineTune: FineTuneParams;
  defaultOverlayPresetId: string | null;
  defaultQrUrlTemplate: string;
  defaultPrinter: string;
  savedLooks: SavedLookMeta[];
  customLuts?: CustomLutMeta[];
  overlayPresets: OverlayPresetMeta[];
  onCreate: (req: CreateEventSessionRequest) => Promise<void>;
  onClose: () => void;
}

function todayIsoDate(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

const ADAPTIVE_STYLE_LABELS: Record<AdaptiveStyle, string> = {
  auto_balance: "Auto Balance",
  cinematic_complementary: "Cinematic Complementary",
  film_emulation: "Film Emulation",
  moody_editorial: "Moody / Editorial",
};

export const EventSessionModal: React.FC<EventSessionModalProps> = ({
  defaultOutputFolder,
  defaultHotFolder,
  defaultGradePreset,
  defaultFineTune,
  defaultOverlayPresetId,
  defaultQrUrlTemplate,
  defaultPrinter,
  savedLooks,
  customLuts = [],
  overlayPresets,
  onCreate,
  onClose,
}) => {
  const [name, setName] = useState("");
  const [date, setDate] = useState(todayIsoDate);
  const [outputFolder, setOutputFolder] = useState(defaultOutputFolder);
  const [hotFolder, setHotFolder] = useState(defaultHotFolder);
  const [gradePreset, setGradePreset] =
    useState<EventGradePreset>(defaultGradePreset);
  const [overlayPresetId, setOverlayPresetId] = useState<string>(
    defaultOverlayPresetId ?? ""
  );
  const [qrUrlTemplate, setQrUrlTemplate] = useState(defaultQrUrlTemplate);
  const [selectedPrinter, setSelectedPrinter] = useState(defaultPrinter);
  const [printers, setPrinters] = useState<PrinterInfo[]>([]);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    chromaApi
      .listPrinters()
      .then((list) => {
        if (cancelled) return;
        setPrinters(list);
        if (!selectedPrinter && list.length > 0) {
          const def = list.find((p) => p.isDefault) ?? list[0];
          setSelectedPrinter(def.name);
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  const gradeSelectValue =
    gradePreset.mode === "adaptive"
      ? `adaptive:${gradePreset.style}`
      : gradePreset.mode === "custom_lut"
      ? `custom_lut:${gradePreset.lutId}`
      : `reference:${gradePreset.savedLookId ?? ""}`;

  const handleGradeSelectChange = (val: string) => {
    if (val.startsWith("adaptive:")) {
      const style = val.replace("adaptive:", "") as AdaptiveStyle;
      setGradePreset({
        mode: "adaptive",
        style,
        skinProtection:
          gradePreset.mode === "adaptive" ? gradePreset.skinProtection : 70,
      });
    } else if (val.startsWith("custom_lut:")) {
      const lutId = val.replace("custom_lut:", "");
      setGradePreset({
        mode: "custom_lut",
        lutId,
        skinProtection:
          gradePreset.mode === "custom_lut" ? gradePreset.skinProtection : 25,
      });
    } else if (val.startsWith("reference:")) {
      const lookId = val.replace("reference:", "") || null;
      setGradePreset({
        mode: "reference",
        savedLookId: lookId,
        colorMatch:
          gradePreset.mode === "reference" ? gradePreset.colorMatch : 85,
        toneMatch:
          gradePreset.mode === "reference" ? gradePreset.toneMatch : 55,
        skinProtection:
          gradePreset.mode === "reference" ? gradePreset.skinProtection : 75,
      });
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim()) {
      setError("Enter an event name to create this workspace.");
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      await onCreate({
        name: name.trim(),
        date: date.trim() || todayIsoDate(),
        outputFolder: outputFolder.trim(),
        hotFolder: hotFolder.trim(),
        activeGradePreset: gradePreset,
        fineTuneState: defaultFineTune,
        overlayPresetId: overlayPresetId || null,
        qrUrlTemplate: qrUrlTemplate.trim(),
        selectedPrinter: selectedPrinter.trim(),
      });
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      className="fixed inset-0 z-50 bg-black/72 flex items-center justify-center p-4"
    >
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-[468px] bg-[#222227] border border-[#3c3c45] rounded-xl shadow-[0_22px_54px_rgba(0,0,0,0.75)] overflow-hidden"
      >
        <div className="flex items-center justify-between px-4 py-3 bg-[#1c1c1c] border-b border-[#323232]">
          <h2 className="text-[13px] font-semibold text-[#f0f0f0]">
            New Event Workspace
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close modal"
            className="p-1 rounded hover:bg-[#303030] text-[#a8a8a8] hover:text-white cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3.5 text-[11.5px] max-h-[75vh] overflow-y-auto">
          {error && (
            <div className="px-3 py-2 rounded bg-[#361b1d] border border-[#6e2c30] text-[#ffc0c4] text-[11px]">
              {error}
            </div>
          )}

          <div className="grid grid-cols-[1fr_144px] gap-2.5">
            <label className="block space-y-1">
              <span className="text-[#dedede] font-medium block">
                Event Name
              </span>
              <input
                type="text"
                autoFocus
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="e.g. ONGC Annual Gala"
                className="w-full px-2.5 py-1.5 rounded bg-[#161616] border border-[#3a3a3a] text-[#f0f0f0] placeholder-[#787878]"
              />
            </label>

            <label className="block space-y-1">
              <span className="text-[#dedede] font-medium flex items-center gap-1">
                <Calendar className="w-3 h-3 text-[#9e9e9e]" />
                <span>Event Date</span>
              </span>
              <input
                type="date"
                value={date}
                onChange={(e) => setDate(e.target.value)}
                className="w-full px-2 py-1.5 rounded bg-[#161616] border border-[#3a3a3a] text-[#f0f0f0] tabular-nums"
              />
            </label>
          </div>

          <div className="space-y-1">
            <span className="text-[#dedede] font-medium block">
              Save / Output Folder
            </span>
            <div className="flex items-center gap-1.5">
              <input
                type="text"
                title={outputFolder || "Event Output Folder"}
                value={outputFolder}
                onChange={(e) => setOutputFolder(e.target.value)}
                placeholder="Select folder for graded event photos..."
                className="flex-1 min-w-0 px-2.5 py-1.5 rounded-lg bg-[#151518] border border-[#383842] text-[#e6e6ec] placeholder-[#787882]"
              />
              <button
                type="button"
                onClick={async () => {
                  const dir = await chromaApi.pickFolder(
                    "Select Event Output Folder"
                  );
                  if (dir) setOutputFolder(dir);
                }}
                className="flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-[#2d2d2d] hover:bg-[#3a3a3a] border border-[#424242] text-[#ebebeb] shrink-0 cursor-pointer"
              >
                <FolderOpen className="w-3.5 h-3.5 text-[#75b8ff]" />
                <span>Browse</span>
              </button>
            </div>
          </div>

          <div className="space-y-1">
            <span className="text-[#dedede] font-medium block">
              Camera Hot Folder{" "}
              <span className="text-[#969696] font-normal">(Optional)</span>
            </span>
            <div className="flex items-center gap-1.5">
              <input
                type="text"
                title={hotFolder || "Incoming Camera Hot Folder"}
                value={hotFolder}
                onChange={(e) => setHotFolder(e.target.value)}
                placeholder="Optional Wi-Fi / FTP / Tether incoming folder..."
                className="flex-1 min-w-0 px-2.5 py-1.5 rounded-lg bg-[#151518] border border-[#383842] text-[#e6e6ec] placeholder-[#787882]"
              />
              <button
                type="button"
                onClick={async () => {
                  const dir = await chromaApi.pickFolder(
                    "Select Incoming Hot Folder"
                  );
                  if (dir) setHotFolder(dir);
                }}
                className="flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-[#2d2d2d] hover:bg-[#3a3a3a] border border-[#424242] text-[#ebebeb] shrink-0 cursor-pointer"
              >
                <FolderOpen className="w-3.5 h-3.5 text-[#a8a8a8]" />
                <span>Browse</span>
              </button>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <label className="block space-y-1">
              <span className="text-[#dedede] font-medium flex items-center gap-1">
                <Sparkles className="w-3 h-3 text-[#75b8ff]" />
                <span>Color Grade Preset</span>
              </span>
              <select
                value={gradeSelectValue}
                onChange={(e) => handleGradeSelectChange(e.target.value)}
                className="w-full px-2 py-1.5 rounded bg-[#161616] border border-[#3a3a3a] text-[#f0f0f0]"
              >
                <optgroup label="Adaptive Auto-Grade">
                  {(
                    Object.entries(ADAPTIVE_STYLE_LABELS) as [
                      AdaptiveStyle,
                      string,
                    ][]
                  ).map(([style, label]) => (
                    <option key={style} value={`adaptive:${style}`}>
                      {label}
                    </option>
                  ))}
                </optgroup>
                {savedLooks.length > 0 && (
                  <optgroup label="Saved Reference Looks">
                    {savedLooks.map((look) => (
                      <option key={look.id} value={`reference:${look.id}`}>
                        {look.name}
                      </option>
                    ))}
                  </optgroup>
                )}
                {customLuts.length > 0 && (
                  <optgroup label="Imported .cube 3D LUTs">
                    {customLuts.map((lut) => (
                      <option key={lut.id} value={`custom_lut:${lut.id}`}>
                        {lut.name} ({lut.originalSize}³)
                      </option>
                    ))}
                  </optgroup>
                )}
              </select>
            </label>

            <label className="block space-y-1">
              <span className="text-[#dedede] font-medium block">
                Frame & Logo Preset
              </span>
              <select
                value={overlayPresetId}
                onChange={(e) => setOverlayPresetId(e.target.value)}
                className="w-full px-2 py-1.5 rounded bg-[#161616] border border-[#3a3a3a] text-[#f0f0f0]"
              >
                <option value="">Current / No Saved Preset</option>
                {overlayPresets.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <label className="block space-y-1">
            <span className="text-[#dedede] font-medium flex items-center gap-1">
              <QrCode className="w-3 h-3 text-[#f5be7d]" />
              <span>
                QR Gallery URL Template{" "}
                <span className="text-[#969696] font-normal">(Optional)</span>
              </span>
            </span>
            <input
              type="text"
              value={qrUrlTemplate}
              onChange={(e) => setQrUrlTemplate(e.target.value)}
              placeholder="https://gallery.example.com/event/{stem}"
              className="w-full px-2.5 py-1.5 rounded bg-[#161616] border border-[#3a3a3a] text-[#f0f0f0] placeholder-[#787878]"
            />
          </label>

          <label className="block space-y-1">
            <span className="text-[#dedede] font-medium flex items-center gap-1">
              <Printer className="w-3 h-3 text-[#89f0c2]" />
              <span>Target Printer</span>
            </span>
            <select
              title={selectedPrinter || "Select target printer"}
              value={selectedPrinter}
              onChange={(e) => setSelectedPrinter(e.target.value)}
              className="w-full px-2.5 py-1.5 rounded-lg bg-[#151518] border border-[#383842] text-[#f0f0f4]"
            >
              <option value="">Select printer later</option>
              {printers.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name}
                  {p.isDefault ? " (Default)" : ""}
                  {p.isOffline ? " [Offline]" : ""}
                </option>
              ))}
              {selectedPrinter &&
                !printers.some((p) => p.name === selectedPrinter) && (
                  <option value={selectedPrinter}>{selectedPrinter}</option>
                )}
            </select>
          </label>
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 bg-[#1c1c1c] border-t border-[#323232]">
          <button
            type="button"
            onClick={onClose}
            className="px-3 py-1.5 rounded bg-[#2d2d2d] hover:bg-[#383838] border border-[#3f3f3f] text-[#dcdcdc] text-[11.5px] cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={submitting || !name.trim()}
            className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-45 text-white font-semibold text-[11.5px] cursor-pointer"
          >
            {submitting && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
            <span>{submitting ? "Creating..." : "Create & Activate Event"}</span>
          </button>
        </div>
      </form>
    </div>
  );
};
