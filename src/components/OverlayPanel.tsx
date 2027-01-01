import React, { useState } from "react";
import {
  AlertTriangle,
  BookmarkPlus,
  ChevronDown,
  ChevronUp,
  Frame,
  QrCode,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import type {
  Anchor9,
  OverlayConfig,
  OverlayPresetMeta,
  OverlayVisualAssets,
  QrEcLevel,
} from "../types/chroma";

interface OverlayPanelProps {
  open: boolean;
  onToggleOpen: () => void;
  config: OverlayConfig;
  activeQrBadge?: string | null;
  assets: OverlayVisualAssets;
  presets: OverlayPresetMeta[];
  activePresetId?: string | null;
  onChange: (next: OverlayConfig) => void;
  onPickPng: (slot: "landscape" | "portrait" | "logo") => void;
  onClearPng: (slot: "landscape" | "portrait" | "logo") => void;
  onSavePreset: (name: string) => Promise<void>;
  onSelectPreset: (id: string) => void;
  onDeletePreset: (id: string) => void;
}

const ANCHOR_GRID: Anchor9[] = [
  "top_left",
  "top_center",
  "top_right",
  "middle_left",
  "center",
  "middle_right",
  "bottom_left",
  "bottom_center",
  "bottom_right",
];

const Anchor9Picker: React.FC<{
  value: Anchor9;
  onChange: (a: Anchor9) => void;
}> = ({ value, onChange }) => (
  <div
    className="grid grid-cols-3 gap-1 w-[58px] p-1 rounded bg-[#151515] border border-[#323232] shrink-0"
    title="9-point placement anchor"
  >
    {ANCHOR_GRID.map((a) => {
      const active = a === value;
      return (
        <button
          key={a}
          type="button"
          onClick={() => onChange(a)}
          title={a.replace("_", " ")}
          className={`w-3.5 h-3.5 rounded-xs border transition-colors cursor-pointer ${
            active
              ? "bg-[#2680eb] border-[#6cb2ff]"
              : "bg-[#282828] border-[#3d3d3d] hover:bg-[#3a3a3a]"
          }`}
        />
      );
    })}
  </div>
);

export const OverlayPanel: React.FC<OverlayPanelProps> = ({
  open,
  onToggleOpen,
  config,
  activeQrBadge,
  assets,
  presets,
  activePresetId,
  onChange,
  onPickPng,
  onClearPng,
  onSavePreset,
  onSelectPreset,
  onDeletePreset,
}) => {
  const [presetName, setPresetName] = useState("");
  const [localPresetId, setLocalPresetId] = useState("");
  const [savingPreset, setSavingPreset] = useState(false);
  const selectedPresetId =
    activePresetId !== undefined ? activePresetId ?? "" : localPresetId;
  const setSelectedPresetId = setLocalPresetId;

  const hasFrameActive =
    config.enableFrame &&
    Boolean(config.landscapeFramePath || config.portraitFramePath);
  const hasLogoActive = config.enableLogo && Boolean(config.logoPath);
  const hasQrActive =
    activeQrBadge !== undefined
      ? Boolean(activeQrBadge)
      : config.enableQr && Boolean(config.qrUrlTemplate.trim());
  const qrBadgeLabel = activeQrBadge || "QR";

  const insertToken = (token: string) => {
    const cur = config.qrUrlTemplate;
    const sep =
      cur.length > 0 && !cur.endsWith("/") && !cur.endsWith("=") && !cur.endsWith("?")
        ? "/"
        : "";
    onChange({
      ...config,
      enableQr: true,
      qrUrlTemplate: `${cur}${sep}${token}`,
    });
  };

  const handleSavePresetSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!presetName.trim()) return;
    setSavingPreset(true);
    try {
      await onSavePreset(presetName.trim());
      setPresetName("");
    } finally {
      setSavingPreset(false);
    }
  };

  return (
    <section className="bg-[#212121] border-t border-[#333333] shrink-0">
      <div
        role="button"
        tabIndex={0}
        onClick={onToggleOpen}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") onToggleOpen();
        }}
        className="w-full flex items-center justify-between px-2.5 py-1.5 hover:bg-[#2a2a2a] transition-colors cursor-pointer"
      >
        <div className="flex items-center gap-1.5 min-w-0">
          <Frame className="w-3.5 h-3.5 text-[#a8a8a8] shrink-0" />
          <span className="text-[11px] font-medium text-[#dfdfdf] truncate">
            Overlay, Frame & QR
          </span>
          {hasFrameActive && (
            <span className="px-1 rounded-xs bg-[#2680eb]/25 border border-[#2680eb]/60 text-[9.5px] text-[#80bdff]">
              Frame
            </span>
          )}
          {hasLogoActive && (
            <span className="px-1 rounded-xs bg-[#2d9d78]/25 border border-[#2d9d78]/60 text-[9.5px] text-[#7ee2b8]">
              Logo
            </span>
          )}
          {hasQrActive && (
            <span className="px-1.5 py-0.2 rounded bg-[#e68619]/22 border border-[#e68619]/55 text-[9.5px] font-medium text-[#f5be7d] shrink-0">
              {qrBadgeLabel}
            </span>
          )}
        </div>
        {open ? (
          <ChevronDown className="w-3.5 h-3.5 text-[#909090] shrink-0" />
        ) : (
          <ChevronUp className="w-3.5 h-3.5 text-[#909090] shrink-0" />
        )}
      </div>

      {open && (
        <div className="px-2.5 pb-2.5 pt-1.5 space-y-2.5 bg-[#1b1b1b] border-t border-[#2d2d2d] max-h-[340px] overflow-y-auto">
          {/* Saved Event Presets Bar */}
          <div className="bg-[#232323] border border-[#323232] rounded p-1.5 space-y-1.5">
            <div className="flex items-center gap-1">
              <select
                value={selectedPresetId}
                onChange={(e) => {
                  const id = e.target.value;
                  setSelectedPresetId(id);
                  if (id) onSelectPreset(id);
                }}
                className="flex-1 min-w-0 px-2 py-1 rounded bg-[#161616] border border-[#353535] text-[10.5px] text-[#e2e2e2]"
              >
                <option value="">Saved Event Presets ({presets.length})</option>
                {presets.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
              {selectedPresetId && (
                <button
                  type="button"
                  onClick={() => {
                    onDeletePreset(selectedPresetId);
                    setSelectedPresetId("");
                  }}
                  title="Delete selected Event Preset"
                  className="p-1 rounded bg-[#2e2223] hover:bg-[#422a2c] border border-[#543235] text-[#ff8b90] cursor-pointer"
                >
                  <Trash2 className="w-3 h-3" />
                </button>
              )}
            </div>

            <form
              onSubmit={handleSavePresetSubmit}
              className="flex items-center gap-1"
            >
              <input
                type="text"
                value={presetName}
                onChange={(e) => setPresetName(e.target.value)}
                placeholder="Save event preset name..."
                className="flex-1 min-w-0 px-2 py-0.5 rounded bg-[#151515] border border-[#333333] text-[10.5px] text-[#e5e5e5] placeholder-[#737373]"
              />
              <button
                type="submit"
                disabled={savingPreset || !presetName.trim()}
                className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#2b2b2b] hover:bg-[#383838] disabled:opacity-45 border border-[#404040] text-[10px] text-[#e2e2e2] cursor-pointer"
              >
                <BookmarkPlus className="w-3 h-3 text-[#6cb2ff]" />
                <span>Save</span>
              </button>
            </form>
          </div>

          {/* 1. Full-Canvas PNG Frame (Landscape + Portrait slots) */}
          <div className="bg-[#232323] border border-[#323232] rounded p-2 space-y-1.5">
            <label className="flex items-center justify-between cursor-pointer">
              <span className="text-[11px] font-medium text-[#e2e2e2]">
                1. Full-Canvas PNG Frame
              </span>
              <input
                type="checkbox"
                checked={config.enableFrame}
                onChange={(e) =>
                  onChange({ ...config, enableFrame: e.target.checked })
                }
                className="accent-[#2680eb]"
              />
            </label>

            <div className="grid grid-cols-2 gap-1.5">
              {(
                [
                  ["landscape", "Landscape PNG", assets.landscapeFrame],
                  ["portrait", "Portrait PNG", assets.portraitFrame],
                ] as const
              ).map(([slot, title, preview]) => (
                <div
                  key={slot}
                  className="bg-[#181818] border border-[#303030] rounded p-1.5 flex flex-col gap-1"
                >
                  <div className="flex items-center justify-between text-[10px] text-[#b4b4b4]">
                    <span>{title}</span>
                    {preview && (
                      <button
                        type="button"
                        onClick={() => onClearPng(slot)}
                        className="text-[#999999] hover:text-[#ff7b80] cursor-pointer"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    )}
                  </div>
                  {preview ? (
                    <button
                      type="button"
                      onClick={() => onPickPng(slot)}
                      className="text-left cursor-pointer space-y-0.5"
                    >
                      <img
                        src={preview.dataUrl}
                        alt={preview.fileName}
                        className="w-full h-10 object-contain bg-[#111111] rounded border border-[#2a2a2a]"
                      />
                      <div className="text-[9.5px] text-[#cfcfcf] truncate">
                        {preview.fileName}
                      </div>
                    </button>
                  ) : (
                    <button
                      type="button"
                      onClick={() => onPickPng(slot)}
                      className="h-12 rounded border border-dashed border-[#3b3b3b] hover:border-[#575757] flex items-center justify-center gap-1 text-[10px] text-[#a2a2a2] cursor-pointer"
                    >
                      <Upload className="w-3 h-3" />
                      <span>Upload</span>
                    </button>
                  )}
                </div>
              ))}
            </div>
          </div>

          {/* 2. Positioned PNG Logo / Watermark */}
          <div className="bg-[#232323] border border-[#323232] rounded p-2 space-y-1.5">
            <label className="flex items-center justify-between cursor-pointer">
              <span className="text-[11px] font-medium text-[#e2e2e2]">
                2. Positioned Logo / Watermark
              </span>
              <input
                type="checkbox"
                checked={config.enableLogo}
                onChange={(e) =>
                  onChange({ ...config, enableLogo: e.target.checked })
                }
                className="accent-[#2680eb]"
              />
            </label>

            <div className="flex items-center gap-2">
              <Anchor9Picker
                value={config.logoAnchor}
                onChange={(a) => onChange({ ...config, logoAnchor: a })}
              />
              <div className="flex-1 min-w-0">
                {assets.logo ? (
                  <div className="flex items-center gap-1.5 bg-[#171717] border border-[#303030] rounded p-1">
                    <img
                      src={assets.logo.dataUrl}
                      alt={assets.logo.fileName}
                      className="w-9 h-9 object-contain bg-[#101010] rounded shrink-0"
                    />
                    <div className="min-w-0 flex-1">
                      <div className="text-[10px] text-[#dfdfdf] truncate">
                        {assets.logo.fileName}
                      </div>
                      <button
                        type="button"
                        onClick={() => onPickPng("logo")}
                        className="text-[9.5px] text-[#6cb2ff] hover:underline cursor-pointer"
                      >
                        Replace PNG
                      </button>
                    </div>
                    <button
                      type="button"
                      onClick={() => onClearPng("logo")}
                      className="p-1 text-[#999999] hover:text-[#ff7b80] cursor-pointer"
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </div>
                ) : (
                  <button
                    type="button"
                    onClick={() => onPickPng("logo")}
                    className="w-full h-11 rounded border border-dashed border-[#3d3d3d] hover:border-[#585858] flex items-center justify-center gap-1 text-[10.5px] text-[#b4b4b4] cursor-pointer"
                  >
                    <Upload className="w-3 h-3" />
                    <span>Upload Transparent Logo PNG</span>
                  </button>
                )}
              </div>
            </div>

            <div className="space-y-1 pt-0.5">
              <div className="grid grid-cols-[54px_1fr_36px] items-center gap-1.5 text-[10.5px]">
                <span className="text-[#bdbdbd]">Scale</span>
                <input
                  type="range"
                  min={5}
                  max={50}
                  step={0.5}
                  value={config.logoScalePct}
                  onChange={(e) =>
                    onChange({
                      ...config,
                      logoScalePct: Number(e.target.value),
                    })
                  }
                  className="cb-slider"
                />
                <span className="tabular-nums text-right text-[#b5b5b5]">
                  {Math.round(config.logoScalePct)}%
                </span>
              </div>
              <div className="grid grid-cols-[54px_1fr_36px] items-center gap-1.5 text-[10.5px]">
                <span className="text-[#bdbdbd]">Margin</span>
                <input
                  type="range"
                  min={0}
                  max={15}
                  step={0.5}
                  value={config.logoMarginPct}
                  onChange={(e) =>
                    onChange({
                      ...config,
                      logoMarginPct: Number(e.target.value),
                    })
                  }
                  className="cb-slider"
                />
                <span className="tabular-nums text-right text-[#b5b5b5]">
                  {config.logoMarginPct.toFixed(1)}%
                </span>
              </div>
              <div className="grid grid-cols-[54px_1fr_36px] items-center gap-1.5 text-[10.5px]">
                <span className="text-[#bdbdbd]">Opacity</span>
                <input
                  type="range"
                  min={10}
                  max={100}
                  step={1}
                  value={config.logoOpacityPct}
                  onChange={(e) =>
                    onChange({
                      ...config,
                      logoOpacityPct: Number(e.target.value),
                    })
                  }
                  className="cb-slider"
                />
                <span className="tabular-nums text-right text-[#b5b5b5]">
                  {Math.round(config.logoOpacityPct)}%
                </span>
              </div>
            </div>
          </div>

          {/* 3. Dynamic Print-Safe QR Code Stamp */}
          <div className="bg-[#232323] border border-[#323232] rounded p-2 space-y-1.5">
            <label className="flex items-center justify-between cursor-pointer">
              <span className="text-[11px] font-medium text-[#e2e2e2] flex items-center gap-1">
                <QrCode className="w-3.5 h-3.5 text-[#e68619]" />
                <span>3. Dynamic QR Code Stamp</span>
              </span>
              <input
                type="checkbox"
                checked={config.enableQr}
                onChange={(e) =>
                  onChange({ ...config, enableQr: e.target.checked })
                }
                className="accent-[#2680eb]"
              />
            </label>

            <input
              type="text"
              value={config.qrUrlTemplate}
              onChange={(e) =>
                onChange({
                  ...config,
                  enableQr: e.target.value.trim().length > 0 ? true : config.enableQr,
                  qrUrlTemplate: e.target.value,
                })
              }
              placeholder="https://gallery.example.com/event/{stem}"
              className="w-full px-2 py-1 rounded bg-[#151515] border border-[#353535] text-[10.5px] text-[#ebebeb] placeholder-[#737373]"
            />

            <div className="flex items-center flex-wrap gap-1">
              <span className="text-[9.5px] text-[#969696]">Tokens:</span>
              {["{stem}", "{filename}", "{index}", "{date}"].map((tok) => (
                <button
                  key={tok}
                  type="button"
                  onClick={() => insertToken(tok)}
                  className="px-1.5 py-0.2 rounded bg-[#191919] hover:bg-[#2f2f2f] border border-[#343434] text-[9.5px] text-[#7cc0ff] tabular-nums cursor-pointer"
                >
                  {tok}
                </button>
              ))}
            </div>

            {assets.qrPreview && (
              <div className="px-2 py-1 rounded bg-[#161616] border border-[#2c2c2c] text-[9.5px] text-[#a8c7ea] truncate">
                <span className="text-[#888888]">Preview URL: </span>
                <span className="tabular-nums">
                  {assets.qrPreview.resolvedUrl}
                </span>
              </div>
            )}

            {/* Placement Mode: 9-Point Anchor vs Custom X% / Y% */}
            <div className="grid grid-cols-2 gap-1 bg-[#171717] p-0.5 rounded border border-[#2f2f2f]">
              <button
                type="button"
                onClick={() => onChange({ ...config, qrPlacement: "anchor" })}
                className={`py-0.5 rounded text-[10px] cursor-pointer ${
                  config.qrPlacement === "anchor"
                    ? "bg-[#2e2e2e] text-white font-medium"
                    : "text-[#a2a2a2]"
                }`}
              >
                9-Point Anchor
              </button>
              <button
                type="button"
                onClick={() =>
                  onChange({ ...config, qrPlacement: "custom_xy" })
                }
                className={`py-0.5 rounded text-[10px] cursor-pointer ${
                  config.qrPlacement === "custom_xy"
                    ? "bg-[#2e2e2e] text-white font-medium"
                    : "text-[#a2a2a2]"
                }`}
              >
                Custom X% / Y%
              </button>
            </div>

            {config.qrPlacement === "anchor" ? (
              <div className="flex items-center gap-2">
                <Anchor9Picker
                  value={config.qrAnchor}
                  onChange={(a) => onChange({ ...config, qrAnchor: a })}
                />
                <div className="flex-1 space-y-1">
                  <div className="grid grid-cols-[46px_1fr_36px] items-center gap-1 text-[10.5px]">
                    <span className="text-[#bdbdbd]">Size</span>
                    <input
                      type="range"
                      min={6}
                      max={22}
                      step={0.5}
                      value={config.qrSizePct}
                      onChange={(e) =>
                        onChange({
                          ...config,
                          qrSizePct: Number(e.target.value),
                        })
                      }
                      className="cb-slider"
                    />
                    <span className="tabular-nums text-right text-[#b5b5b5]">
                      {config.qrSizePct.toFixed(1)}%
                    </span>
                  </div>
                  <div className="grid grid-cols-[46px_1fr_36px] items-center gap-1 text-[10.5px]">
                    <span className="text-[#bdbdbd]">Margin</span>
                    <input
                      type="range"
                      min={0}
                      max={15}
                      step={0.5}
                      value={config.qrMarginPct}
                      onChange={(e) =>
                        onChange({
                          ...config,
                          qrMarginPct: Number(e.target.value),
                        })
                      }
                      className="cb-slider"
                    />
                    <span className="tabular-nums text-right text-[#b5b5b5]">
                      {config.qrMarginPct.toFixed(1)}%
                    </span>
                  </div>
                </div>
              </div>
            ) : (
              <div className="space-y-1">
                <div className="grid grid-cols-[54px_1fr_36px] items-center gap-1 text-[10.5px]">
                  <span className="text-[#bdbdbd]">Size</span>
                  <input
                    type="range"
                    min={6}
                    max={22}
                    step={0.5}
                    value={config.qrSizePct}
                    onChange={(e) =>
                      onChange({ ...config, qrSizePct: Number(e.target.value) })
                    }
                    className="cb-slider"
                  />
                  <span className="tabular-nums text-right text-[#b5b5b5]">
                    {config.qrSizePct.toFixed(1)}%
                  </span>
                </div>
                <div className="grid grid-cols-[54px_1fr_36px] items-center gap-1 text-[10.5px]">
                  <span className="text-[#bdbdbd]">Land X</span>
                  <input
                    type="range"
                    min={0}
                    max={100}
                    step={0.5}
                    value={config.qrLandscapeXyPct[0]}
                    onChange={(e) =>
                      onChange({
                        ...config,
                        qrLandscapeXyPct: [
                          Number(e.target.value),
                          config.qrLandscapeXyPct[1],
                        ],
                      })
                    }
                    className="cb-slider"
                  />
                  <span className="tabular-nums text-right text-[#b5b5b5]">
                    {config.qrLandscapeXyPct[0].toFixed(0)}%
                  </span>
                </div>
                <div className="grid grid-cols-[54px_1fr_36px] items-center gap-1 text-[10.5px]">
                  <span className="text-[#bdbdbd]">Land Y</span>
                  <input
                    type="range"
                    min={0}
                    max={100}
                    step={0.5}
                    value={config.qrLandscapeXyPct[1]}
                    onChange={(e) =>
                      onChange({
                        ...config,
                        qrLandscapeXyPct: [
                          config.qrLandscapeXyPct[0],
                          Number(e.target.value),
                        ],
                      })
                    }
                    className="cb-slider"
                  />
                  <span className="tabular-nums text-right text-[#b5b5b5]">
                    {config.qrLandscapeXyPct[1].toFixed(0)}%
                  </span>
                </div>

                <label className="flex items-center gap-1.5 text-[10px] text-[#bdbdbd] pt-0.5 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={config.qrSeparatePortraitXy}
                    onChange={(e) =>
                      onChange({
                        ...config,
                        qrSeparatePortraitXy: e.target.checked,
                      })
                    }
                    className="accent-[#2680eb]"
                  />
                  <span>Separate Portrait Frame X% / Y%</span>
                </label>

                {config.qrSeparatePortraitXy && (
                  <>
                    <div className="grid grid-cols-[54px_1fr_36px] items-center gap-1 text-[10.5px]">
                      <span className="text-[#bdbdbd]">Port X</span>
                      <input
                        type="range"
                        min={0}
                        max={100}
                        step={0.5}
                        value={config.qrPortraitXyPct[0]}
                        onChange={(e) =>
                          onChange({
                            ...config,
                            qrPortraitXyPct: [
                              Number(e.target.value),
                              config.qrPortraitXyPct[1],
                            ],
                          })
                        }
                        className="cb-slider"
                      />
                      <span className="tabular-nums text-right text-[#b5b5b5]">
                        {config.qrPortraitXyPct[0].toFixed(0)}%
                      </span>
                    </div>
                    <div className="grid grid-cols-[54px_1fr_36px] items-center gap-1 text-[10.5px]">
                      <span className="text-[#bdbdbd]">Port Y</span>
                      <input
                        type="range"
                        min={0}
                        max={100}
                        step={0.5}
                        value={config.qrPortraitXyPct[1]}
                        onChange={(e) =>
                          onChange({
                            ...config,
                            qrPortraitXyPct: [
                              config.qrPortraitXyPct[0],
                              Number(e.target.value),
                            ],
                          })
                        }
                        className="cb-slider"
                      />
                      <span className="tabular-nums text-right text-[#b5b5b5]">
                        {config.qrPortraitXyPct[1].toFixed(0)}%
                      </span>
                    </div>
                  </>
                )}
              </div>
            )}

            {config.qrSizePct < 9.0 && (
              <div className="flex items-center gap-1 px-2 py-1 rounded bg-[#2d2215] border border-[#523c1f] text-[10px] text-[#f2be7e]">
                <AlertTriangle className="w-3 h-3 text-[#e68619] shrink-0" />
                <span>
                  Below 9% may scan slowly on 4×6 prints (11–14% recommended).
                </span>
              </div>
            )}

            {/* QR Foreground / Backing Card / Error Correction */}
            <div className="grid grid-cols-3 gap-1.5 pt-1 items-center text-[10px]">
              <label className="flex items-center gap-1 bg-[#181818] px-1.5 py-1 rounded border border-[#303030]">
                <input
                  type="color"
                  value={config.qrFgHex}
                  onChange={(e) =>
                    onChange({ ...config, qrFgHex: e.target.value })
                  }
                  className="w-3.5 h-3.5 bg-transparent border-0 p-0 cursor-pointer"
                />
                <span className="text-[#c8c8c8]">QR Ink</span>
              </label>

              <label className="flex items-center gap-1 bg-[#181818] px-1.5 py-1 rounded border border-[#303030]">
                <input
                  type="color"
                  value={config.qrBgHex}
                  onChange={(e) =>
                    onChange({ ...config, qrBgHex: e.target.value })
                  }
                  className="w-3.5 h-3.5 bg-transparent border-0 p-0 cursor-pointer"
                />
                <span className="text-[#c8c8c8]">Pad</span>
              </label>

              <select
                value={config.qrEcLevel}
                onChange={(e) =>
                  onChange({
                    ...config,
                    qrEcLevel: e.target.value as QrEcLevel,
                  })
                }
                title="QR Error Correction Level"
                className="px-1.5 py-1 rounded bg-[#181818] border border-[#303030] text-[#d4d4d4]"
              >
                <option value="m">ECC: M (15%)</option>
                <option value="q">ECC: Q (Print)</option>
              </select>
            </div>

            <label className="flex items-center gap-1.5 text-[10.5px] text-[#cccccc] cursor-pointer pt-0.5">
              <input
                type="checkbox"
                checked={config.qrRoundedCard}
                onChange={(e) =>
                  onChange({ ...config, qrRoundedCard: e.target.checked })
                }
                className="accent-[#2680eb]"
              />
              <span>Rounded Backing Card & ≥2-Module Quiet Zone</span>
            </label>
          </div>

          {/* Dual-Save Clean Archive Option */}
          <label className="flex items-start gap-2 bg-[#232323] border border-[#323232] rounded p-2 cursor-pointer">
            <input
              type="checkbox"
              checked={config.alsoSaveCleanCopy}
              onChange={(e) =>
                onChange({ ...config, alsoSaveCleanCopy: e.target.checked })
              }
              className="mt-0.5 accent-[#2680eb]"
            />
            <span className="text-[10.5px] text-[#d4d4d4] leading-snug">
              Also save clean graded copy (no frame, logo, or QR) into{" "}
              <code className="text-[#8cc4ff]">Clean/</code> subfolder
            </span>
          </label>
        </div>
      )}
    </section>
  );
};
