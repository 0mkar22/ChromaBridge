import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Download,
  ImagePlus,
  Loader2,
  Printer,
  QrCode,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  OverlayAssetPreview,
  PaperSizePreset,
  PrintFitMode,
  PrinterInfo,
  QrBooleanMatrix,
} from "../types/chroma";

export type EventQrCardTemplate =
  | "minimal_studio"
  | "dark_luxe"
  | "soft_editorial";

export type EventQrCardPaperSize = "4x6" | "5x7" | "a4";

interface PaperSpec {
  label: string;
  dimensionsLabel: string;
  widthPx: number;
  heightPx: number;
  preset: PaperSizePreset;
}

const PAPER_SPECS: Record<EventQrCardPaperSize, PaperSpec> = {
  "4x6": {
    label: "4×6 in",
    dimensionsLabel: "1200 × 1800 px · 300 DPI",
    widthPx: 1200,
    heightPx: 1800,
    preset: "4x6",
  },
  "5x7": {
    label: "5×7 in",
    dimensionsLabel: "1500 × 2100 px · 300 DPI",
    widthPx: 1500,
    heightPx: 2100,
    preset: "5x7",
  },
  a4: {
    label: "A4 Portrait",
    dimensionsLabel: "2480 × 3508 px · 300 DPI",
    widthPx: 2480,
    heightPx: 3508,
    preset: "a4",
  },
};

const TEMPLATES: Array<{
  id: EventQrCardTemplate;
  title: string;
  subtitle: string;
  swatchBg: string;
  swatchBorder: string;
  swatchText: string;
}> = [
  {
    id: "minimal_studio",
    title: "Minimal Studio",
    subtitle: "Crisp white gallery sign",
    swatchBg: "#FFFFFF",
    swatchBorder: "#D5D9E0",
    swatchText: "#14161A",
  },
  {
    id: "dark_luxe",
    title: "Dark Luxe",
    subtitle: "Charcoal & warm gold border",
    swatchBg: "#131316",
    swatchBorder: "#C9A96E",
    swatchText: "#F5F0E6",
  },
  {
    id: "soft_editorial",
    title: "Soft Editorial",
    subtitle: "Warm ivory & serif headline",
    swatchBg: "#F7F3EB",
    swatchBorder: "#C4B59B",
    swatchText: "#1F1C18",
  },
];

interface EventQrCardModalProps {
  open: boolean;
  folderUrl: string;
  defaultHeadline: string;
  defaultFooterNote: string;
  outputFolder: string;
  defaultLogoPath?: string | null;
  defaultPrinterName: string;
  onClose: () => void;
  onStatusToast: (msg: string, isError?: boolean) => void;
}

function wrapCanvasLines(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  maxLines: number
): string[] {
  const words = text.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const lines: string[] = [];
  let current = words[0];

  for (let i = 1; i < words.length; i++) {
    const candidate = `${current} ${words[i]}`;
    if (ctx.measureText(candidate).width <= maxWidth) {
      current = candidate;
    } else {
      lines.push(current);
      current = words[i];
      if (lines.length === maxLines - 1) {
        for (let j = i + 1; j < words.length; j++) {
          const nextTry = `${current} ${words[j]}`;
          if (ctx.measureText(`${nextTry}…`).width <= maxWidth) {
            current = nextTry;
          } else {
            current = `${current}…`;
            break;
          }
        }
        break;
      }
    }
  }
  lines.push(current);
  return lines.slice(0, maxLines);
}

function drawRoundedRectPath(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number
) {
  const radius = Math.max(0, Math.min(r, Math.min(w, h) / 2));
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.lineTo(x + w - radius, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + radius);
  ctx.lineTo(x + w, y + h - radius);
  ctx.quadraticCurveTo(x + w, y + h, x + w - radius, y + h);
  ctx.lineTo(x + radius, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - radius);
  ctx.lineTo(x, y + radius);
  ctx.quadraticCurveTo(x, y, x + radius, y);
  ctx.closePath();
}

export const EventQrCardModal: React.FC<EventQrCardModalProps> = ({
  open,
  folderUrl,
  defaultHeadline,
  defaultFooterNote,
  outputFolder,
  defaultLogoPath,
  defaultPrinterName,
  onClose,
  onStatusToast,
}) => {
  const [template, setTemplate] =
    useState<EventQrCardTemplate>("minimal_studio");
  const [paperSize, setPaperSize] = useState<EventQrCardPaperSize>("4x6");
  const [headline, setHeadline] = useState<string>(defaultHeadline);
  const [subtitle, setSubtitle] = useState<string>(
    "Scan to View & Download Event Photos"
  );
  const [footerNote, setFooterNote] = useState<string>(defaultFooterNote);
  const [logoAsset, setLogoAsset] = useState<OverlayAssetPreview | null>(null);
  const [logoImageEl, setLogoImageEl] = useState<HTMLImageElement | null>(null);

  const [qrMatrix, setQrMatrix] = useState<QrBooleanMatrix | null>(null);
  const [qrError, setQrError] = useState<string | null>(null);

  const [printers, setPrinters] = useState<PrinterInfo[]>([]);
  const [printerName, setPrinterName] = useState<string>(defaultPrinterName);
  const [fitMode, setFitMode] = useState<PrintFitMode>("fill_borderless");
  const [copies, setCopies] = useState<number>(1);
  const [busyPrinting, setBusyPrinting] = useState<boolean>(false);
  const [busySaving, setBusySaving] = useState<boolean>(false);

  const previewCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const hiResCanvasRef = useRef<HTMLCanvasElement | null>(null);

  // Sync defaults when modal opens for a different event
  useEffect(() => {
    if (!open) return;
    setHeadline(defaultHeadline || "Event Photo Gallery");
    setFooterNote(defaultFooterNote || new Date().toISOString().slice(0, 10));
  }, [open, defaultHeadline, defaultFooterNote]);

  // Load optional default studio logo if configured in Overlay settings
  useEffect(() => {
    if (!open || !defaultLogoPath || logoAsset) return;
    let cancelled = false;
    chromaApi
      .loadOverlayAssetPreview(defaultLogoPath)
      .then((asset) => {
        if (!cancelled) setLogoAsset(asset);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [open, defaultLogoPath]);

  // Decode logo HTMLImageElement whenever `logoAsset` changes
  useEffect(() => {
    if (!logoAsset) {
      setLogoImageEl(null);
      return;
    }
    const img = new Image();
    img.onload = () => setLogoImageEl(img);
    img.onerror = () => setLogoImageEl(null);
    img.src = logoAsset.dataUrl;
  }, [logoAsset]);

  // Fetch printers & exact boolean QR matrix from Rust
  useEffect(() => {
    if (!open) return;
    let cancelled = false;

    chromaApi
      .listPrinters()
      .then((list) => {
        if (cancelled) return;
        setPrinters(list);
        setPrinterName((prev) => {
          if (prev && list.some((p) => p.name === prev)) return prev;
          if (
            defaultPrinterName &&
            list.some((p) => p.name === defaultPrinterName)
          ) {
            return defaultPrinterName;
          }
          const def = list.find((p) => p.isDefault);
          return def?.name ?? list[0]?.name ?? "";
        });
      })
      .catch(() => {});

    if (folderUrl.trim()) {
      setQrError(null);
      chromaApi
        .generateQrMatrix(folderUrl.trim(), "m")
        .then((mat) => {
          if (!cancelled) setQrMatrix(mat);
        })
        .catch((err) => {
          if (!cancelled) setQrError(String(err));
        });
    }

    return () => {
      cancelled = true;
    };
  }, [open, folderUrl, defaultPrinterName]);

  // Esc key closes modal cleanly
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  const activeSpec = useMemo(() => PAPER_SPECS[paperSize], [paperSize]);

  // Core 300-DPI Renderer with Exact Integer Nearest-Neighbor QR Module Drawing
  const renderHighResCard = useCallback((): HTMLCanvasElement | null => {
    if (!qrMatrix || qrMatrix.size <= 0) return null;
    if (!hiResCanvasRef.current) {
      hiResCanvasRef.current = document.createElement("canvas");
    }
    const canvas = hiResCanvasRef.current;
    const W = activeSpec.widthPx;
    const H = activeSpec.heightPx;
    canvas.width = W;
    canvas.height = H;

    const ctx = canvas.getContext("2d");
    if (!ctx) return null;

    const u = W / 1200; // Base scale unit normalized to 4x6 @ 300 DPI (1200px wide)

    // 1. Background & Structural Borders
    if (template === "minimal_studio") {
      ctx.fillStyle = "#FFFFFF";
      ctx.fillRect(0, 0, W, H);

      const inset = Math.round(58 * u);
      ctx.strokeStyle = "#DCE0E8";
      ctx.lineWidth = Math.max(2, Math.round(2.5 * u));
      ctx.strokeRect(inset, inset, W - inset * 2, H - inset * 2);
    } else if (template === "dark_luxe") {
      const grad = ctx.createRadialGradient(
        W * 0.5,
        H * 0.42,
        W * 0.08,
        W * 0.5,
        H * 0.5,
        H * 0.78
      );
      grad.addColorStop(0, "#1B1B20");
      grad.addColorStop(1, "#0D0D10");
      ctx.fillStyle = grad;
      ctx.fillRect(0, 0, W, H);

      const outerInset = Math.round(54 * u);
      const innerInset = Math.round(70 * u);
      ctx.strokeStyle = "#C9A96E";
      ctx.lineWidth = Math.max(2, Math.round(3 * u));
      ctx.strokeRect(
        outerInset,
        outerInset,
        W - outerInset * 2,
        H - outerInset * 2
      );

      ctx.strokeStyle = "rgba(201, 169, 110, 0.36)";
      ctx.lineWidth = Math.max(1, Math.round(1.5 * u));
      ctx.strokeRect(
        innerInset,
        innerInset,
        W - innerInset * 2,
        H - innerInset * 2
      );
    } else {
      // Soft Editorial
      ctx.fillStyle = "#F7F3EB";
      ctx.fillRect(0, 0, W, H);

      const ruleMarginX = Math.round(120 * u);
      const topRuleY = Math.round(108 * u);
      const botRuleY = H - Math.round(108 * u);
      ctx.strokeStyle = "#C5B69C";
      ctx.lineWidth = Math.max(2, Math.round(2.5 * u));

      ctx.beginPath();
      ctx.moveTo(ruleMarginX, topRuleY);
      ctx.lineTo(W - ruleMarginX, topRuleY);
      ctx.moveTo(ruleMarginX, botRuleY);
      ctx.lineTo(W - ruleMarginX, botRuleY);
      ctx.stroke();

      // Subtle editorial center diamond ornament on top/bottom rules
      const drawDiamond = (cx: number, cy: number, r: number) => {
        ctx.fillStyle = "#B4A284";
        ctx.beginPath();
        ctx.moveTo(cx, cy - r);
        ctx.lineTo(cx + r, cy);
        ctx.lineTo(cx, cy + r);
        ctx.lineTo(cx - r, cy);
        ctx.closePath();
        ctx.fill();
      };
      drawDiamond(W / 2, topRuleY, Math.round(7 * u));
      drawDiamond(W / 2, botRuleY, Math.round(7 * u));
    }

    const contentMaxW = Math.round(W - 220 * u);
    let cursorY = Math.round(168 * u);

    // 2. Optional Studio / Event Logo above Headline
    if (logoImageEl && logoImageEl.naturalWidth > 0) {
      const maxLogoW = Math.round(340 * u);
      const maxLogoH = Math.round(135 * u);
      const scale = Math.min(
        maxLogoW / logoImageEl.naturalWidth,
        maxLogoH / logoImageEl.naturalHeight
      );
      const drawW = Math.round(logoImageEl.naturalWidth * scale);
      const drawH = Math.round(logoImageEl.naturalHeight * scale);
      const drawX = Math.round((W - drawW) / 2);
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(logoImageEl, drawX, cursorY, drawW, drawH);
      cursorY += drawH + Math.round(48 * u);
    } else {
      cursorY += Math.round(44 * u);
    }

    // 3. Headline
    const headlineColor =
      template === "dark_luxe"
        ? "#F6F1E7"
        : template === "soft_editorial"
        ? "#1E1B17"
        : "#121417";
    const headlineFontFamily =
      template === "soft_editorial"
        ? 'Georgia, "Times New Roman", serif'
        : '"Segoe UI Variable Display", "Segoe UI", -apple-system, sans-serif';
    const headlineWeight = template === "soft_editorial" ? "600" : "700";
    const headlineSize = Math.round(68 * u);

    ctx.fillStyle = headlineColor;
    ctx.font = `${headlineWeight} ${headlineSize}px ${headlineFontFamily}`;
    ctx.textAlign = "center";
    ctx.textBaseline = "top";

    const headlineLines = wrapCanvasLines(
      ctx,
      headline || "Event Photo Gallery",
      contentMaxW,
      2
    );
    const headlineLineH = Math.round(82 * u);
    for (const line of headlineLines) {
      ctx.fillText(line, W / 2, cursorY);
      cursorY += headlineLineH;
    }

    // 4. Subtitle / Call to Action
    cursorY += Math.round(18 * u);
    const subtitleColor =
      template === "dark_luxe"
        ? "#D4B67E"
        : template === "soft_editorial"
        ? "#574F44"
        : "#4B515D";
    const subtitleSize = Math.round(33 * u);
    ctx.fillStyle = subtitleColor;
    ctx.font = `500 ${subtitleSize}px "Segoe UI Variable Text", "Segoe UI", -apple-system, sans-serif`;
    const subLines = wrapCanvasLines(ctx, subtitle, contentMaxW, 2);
    const subLineH = Math.round(44 * u);
    for (const line of subLines) {
      ctx.fillText(line, W / 2, cursorY);
      cursorY += subLineH;
    }

    // 5. Crisp 300-DPI Integer Nearest-Neighbor QR Backing Card
    // Guarantee >= 3-module white quiet zone (exceeds >= 2-module print requirement)
    const quietModules = 3;
    const totalModules = qrMatrix.size + quietModules * 2;
    const footerReserve = Math.round(230 * u);
    const availableVert = Math.max(
      Math.round(420 * u),
      H - cursorY - footerReserve
    );
    const desiredCardBox = Math.min(
      Math.round(690 * u),
      Math.round(availableVert * 0.86)
    );
    const modulePx = Math.max(4, Math.floor(desiredCardBox / totalModules));
    const qrMatrixPx = modulePx * qrMatrix.size;
    const quietPadPx = modulePx * quietModules;
    const cardPx = qrMatrixPx + quietPadPx * 2;

    const cardX = Math.floor((W - cardPx) / 2);
    const cardY = Math.floor(cursorY + (availableVert - cardPx) / 2);
    const cardRadius =
      template === "dark_luxe"
        ? Math.round(28 * u)
        : template === "minimal_studio"
        ? Math.round(20 * u)
        : Math.round(14 * u);

    // Subtle soft physical shadow on light/dark card
    ctx.save();
    ctx.shadowColor =
      template === "dark_luxe"
        ? "rgba(0, 0, 0, 0.55)"
        : "rgba(18, 20, 26, 0.08)";
    ctx.shadowBlur = Math.round(28 * u);
    ctx.shadowOffsetX = 0;
    ctx.shadowOffsetY = Math.round(10 * u);
    ctx.fillStyle = "#FFFFFF";
    drawRoundedRectPath(ctx, cardX, cardY, cardPx, cardPx, cardRadius);
    ctx.fill();
    ctx.restore();

    // Crisp hairline border around white QR backing card
    ctx.strokeStyle =
      template === "dark_luxe"
        ? "#C9A96E"
        : template === "soft_editorial"
        ? "#D8CEBC"
        : "#E1E5EC";
    ctx.lineWidth = Math.max(2, Math.round(2.5 * u));
    drawRoundedRectPath(ctx, cardX, cardY, cardPx, cardPx, cardRadius);
    ctx.stroke();

    // Exact integer nearest-neighbor module blocks (zero anti-aliasing blur!)
    ctx.imageSmoothingEnabled = false;
    ctx.fillStyle = "#000000";
    const qrOriginX = cardX + quietPadPx;
    const qrOriginY = cardY + quietPadPx;
    const mSize = qrMatrix.size;
    for (let row = 0; row < mSize; row++) {
      const rowOffset = row * mSize;
      const py = qrOriginY + row * modulePx;
      for (let col = 0; col < mSize; col++) {
        if (qrMatrix.modules[rowOffset + col]) {
          ctx.fillRect(qrOriginX + col * modulePx, py, modulePx, modulePx);
        }
      }
    }

    // 6. Footer Note
    if (footerNote.trim()) {
      const footerY = H - Math.round(162 * u);
      ctx.fillStyle =
        template === "dark_luxe"
          ? "#9B9386"
          : template === "soft_editorial"
          ? "#7C7263"
          : "#747B88";
      ctx.font = `500 ${Math.round(
        26 * u
      )}px "Segoe UI Variable Text", "Segoe UI", -apple-system, sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "top";
      const footerLines = wrapCanvasLines(ctx, footerNote, contentMaxW, 1);
      if (footerLines[0]) {
        ctx.fillText(footerLines[0], W / 2, footerY);
      }
    }

    return canvas;
  }, [
    qrMatrix,
    activeSpec,
    template,
    logoImageEl,
    headline,
    subtitle,
    footerNote,
  ]);

  // Repaint visible live preview canvas whenever any field or preset changes
  useEffect(() => {
    if (!open) return;
    const hiRes = renderHighResCard();
    const preview = previewCanvasRef.current;
    if (!hiRes || !preview) return;

    const previewScale = 0.34;
    preview.width = Math.round(hiRes.width * previewScale);
    preview.height = Math.round(hiRes.height * previewScale);
    const pCtx = preview.getContext("2d");
    if (!pCtx) return;
    pCtx.imageSmoothingEnabled = true;
    pCtx.imageSmoothingQuality = "high";
    pCtx.clearRect(0, 0, preview.width, preview.height);
    pCtx.drawImage(hiRes, 0, 0, preview.width, preview.height);
  }, [open, renderHighResCard]);

  if (!open) return null;

  const handleUploadLogo = async () => {
    const path = await chromaApi.pickPngFile(
      "Select Transparent Studio or Event Logo PNG"
    );
    if (!path) return;
    try {
      const asset = await chromaApi.loadOverlayAssetPreview(path);
      setLogoAsset(asset);
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  const handlePrintCard = async () => {
    if (!printerName.trim()) {
      onStatusToast("Select a target printer first.", true);
      return;
    }
    const hiRes = renderHighResCard();
    if (!hiRes) {
      onStatusToast("QR code matrix is still preparing.", true);
      return;
    }
    setBusyPrinting(true);
    try {
      const pngDataUrl = hiRes.toDataURL("image/png");
      const job = await chromaApi.printRawPngCard({
        pngBase64: pngDataUrl,
        label: `${headline.trim() || "Event"} — QR Sign (${activeSpec.label})`,
        printJob: {
          printerName: printerName.trim(),
          paperSize: activeSpec.preset,
          fitMode,
          orientation: "portrait",
          copies: Math.max(1, Math.min(20, copies)),
          mediaType: "auto_photo",
        },
      });
      onStatusToast(
        `Queued 300-DPI Event QR Card on ${job.targetPrinter} (${activeSpec.label})`
      );
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setBusyPrinting(false);
    }
  };

  const handleSavePng = async () => {
    const hiRes = renderHighResCard();
    if (!hiRes) {
      onStatusToast("QR code matrix is still preparing.", true);
      return;
    }
    const safeTitle = (headline.trim() || "Event_Album")
      .replace(/[^a-zA-Z0-9_-]+/g, "_")
      .replace(/^_+|_+$/g, "");
    const fileName = `${safeTitle || "Event"}_QR_Card_${paperSize}_300dpi.png`;

    let destPath: string | null = null;
    if (outputFolder.trim()) {
      const sep = outputFolder.includes("\\") ? "\\" : "/";
      destPath = `${outputFolder.replace(/[\\/]+$/, "")}${sep}${fileName}`;
    } else {
      destPath = await chromaApi.pickSavePngCardPath(fileName);
    }
    if (!destPath) return;

    setBusySaving(true);
    try {
      const pngDataUrl = hiRes.toDataURL("image/png");
      const saved = await chromaApi.saveRawPngCard(pngDataUrl, destPath);
      onStatusToast(`Saved 300-DPI Event QR Card PNG to ${saved}`);
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setBusySaving(false);
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-[2px] flex items-center justify-center p-4 select-none"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-[880px] max-w-[96vw] max-h-[92vh] bg-[#1e1e22] border border-[#38383f] rounded-xl shadow-[0_24px_64px_rgba(0,0,0,0.72)] flex flex-col overflow-hidden"
      >
        {/* Header */}
        <div className="px-4 py-3 bg-[#17171a] border-b border-[#2f2f36] flex items-center justify-between gap-3 shrink-0">
          <div className="flex items-center gap-2.5 min-w-0">
            <QrCode className="w-4 h-4 text-[#75b8ff] shrink-0" />
            <h2 className="text-[13.5px] font-semibold text-[#f2f2f4] truncate">
              Printable Event Gallery QR Card Designer
            </h2>
            <span className="px-2 py-0.5 rounded-md bg-[#252830] border border-[#363b47] text-[10.5px] text-[#b8c4d9] tabular-nums shrink-0">
              {activeSpec.dimensionsLabel}
            </span>
          </div>
          <button
            type="button"
            onClick={onClose}
            title="Close (Esc)"
            className="p-1.5 rounded-lg hover:bg-[#2c2c33] text-[#a8a8b2] hover:text-white transition-colors cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body: Left Live Sheet Preview + Right Controls */}
        <div className="flex-1 min-h-0 grid grid-cols-1 md:grid-cols-[1fr_360px] overflow-hidden">
          {/* Left: Realistic Paper Sheet Mockup */}
          <div className="bg-[#131316] p-5 flex flex-col items-center justify-center overflow-auto min-h-[360px]">
            {qrError ? (
              <div className="px-4 py-3 rounded-lg bg-[#361b1e] border border-[#6e2e35] text-[#ffb8be] text-[11.5px] max-w-sm text-center">
                {qrError}
              </div>
            ) : !qrMatrix ? (
              <div className="flex items-center gap-2 text-[#a0a0aa] text-[12px]">
                <Loader2 className="w-4 h-4 animate-spin text-[#75b8ff]" />
                <span>Rendering 300-DPI QR matrix...</span>
              </div>
            ) : (
              <div className="flex flex-col items-center gap-2.5">
                <div className="p-2 rounded-lg bg-[#1c1c21] border border-[#2d2d35] shadow-[0_18px_42px_rgba(0,0,0,0.65)]">
                  <canvas
                    ref={previewCanvasRef}
                    className="block max-h-[58vh] w-auto rounded-[3px]"
                  />
                </div>
                <div
                  title={folderUrl}
                  className="max-w-[360px] truncate text-[10.5px] text-[#8d8d98] tabular-nums"
                >
                  Target Album: {folderUrl}
                </div>
              </div>
            )}
          </div>

          {/* Right: Customization & 300-DPI Print Controls */}
          <div className="border-t md:border-t-0 md:border-l border-[#2f2f36] bg-[#1c1c20] p-4 overflow-y-auto space-y-3.5 text-[11.5px]">
            {/* Design Templates */}
            <div className="space-y-1.5">
              <label className="block font-semibold text-[#e5e5ea]">
                Card Design Preset
              </label>
              <div className="grid grid-cols-3 gap-1.5">
                {TEMPLATES.map((tpl) => {
                  const active = template === tpl.id;
                  return (
                    <button
                      key={tpl.id}
                      type="button"
                      onClick={() => setTemplate(tpl.id)}
                      className={`p-2 rounded-lg border text-left transition-colors cursor-pointer ${
                        active
                          ? "bg-[#243247] border-[#4988e5] text-white"
                          : "bg-[#161619] border-[#2e2e35] text-[#c4c4cc] hover:border-[#454550]"
                      }`}
                    >
                      <div className="flex items-center gap-1.5 mb-1">
                        <span
                          className="w-3.5 h-3.5 rounded-sm shrink-0 border"
                          style={{
                            backgroundColor: tpl.swatchBg,
                            borderColor: tpl.swatchBorder,
                          }}
                        />
                        <span className="font-semibold text-[11px] truncate">
                          {tpl.title}
                        </span>
                      </div>
                      <div className="text-[9.5px] text-[#9696a2] leading-tight line-clamp-2">
                        {tpl.subtitle}
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Paper Size */}
            <div className="space-y-1.5">
              <label className="block font-semibold text-[#e5e5ea]">
                Paper Size (300 DPI Portrait)
              </label>
              <div className="grid grid-cols-3 gap-1.5">
                {(["4x6", "5x7", "a4"] as EventQrCardPaperSize[]).map((sz) => {
                  const spec = PAPER_SPECS[sz];
                  const active = paperSize === sz;
                  return (
                    <button
                      key={sz}
                      type="button"
                      onClick={() => setPaperSize(sz)}
                      className={`py-1.5 px-2.5 rounded-lg border text-[11px] font-semibold transition-colors cursor-pointer ${
                        active
                          ? "bg-[#2680eb] border-[#4a9eff] text-white"
                          : "bg-[#161619] border-[#2e2e35] text-[#c2c2ca] hover:text-white hover:border-[#454550]"
                      }`}
                    >
                      {spec.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Text Fields */}
            <div className="space-y-2">
              <div>
                <label className="block text-[11px] font-medium text-[#cfcfd6] mb-1">
                  Headline
                </label>
                <input
                  type="text"
                  value={headline}
                  onChange={(e) => setHeadline(e.target.value)}
                  placeholder="Event Name"
                  className="w-full px-2.5 py-1.5 rounded-lg bg-[#141417] border border-[#34343d] text-[#f0f0f4] text-[11.5px]"
                />
              </div>

              <div>
                <label className="block text-[11px] font-medium text-[#cfcfd6] mb-1">
                  Call to Action / Subtitle
                </label>
                <input
                  type="text"
                  value={subtitle}
                  onChange={(e) => setSubtitle(e.target.value)}
                  placeholder="Scan to View & Download Event Photos"
                  className="w-full px-2.5 py-1.5 rounded-lg bg-[#141417] border border-[#34343d] text-[#f0f0f4] text-[11.5px]"
                />
              </div>

              <div>
                <label className="block text-[11px] font-medium text-[#cfcfd6] mb-1">
                  Footer Note
                </label>
                <input
                  type="text"
                  value={footerNote}
                  onChange={(e) => setFooterNote(e.target.value)}
                  placeholder="Date or Studio Credit"
                  className="w-full px-2.5 py-1.5 rounded-lg bg-[#141417] border border-[#34343d] text-[#f0f0f4] text-[11.5px]"
                />
              </div>
            </div>

            {/* Optional Studio / Event Logo */}
            <div className="space-y-1.5">
              <label className="block text-[11px] font-medium text-[#cfcfd6]">
                Event / Studio Logo (Transparent PNG)
              </label>
              {logoAsset ? (
                <div className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg bg-[#141417] border border-[#34343d]">
                  <div className="flex items-center gap-2 min-w-0">
                    <img
                      src={logoAsset.dataUrl}
                      alt="Logo"
                      className="w-7 h-7 object-contain rounded bg-[#222228] p-0.5 shrink-0"
                    />
                    <span
                      title={logoAsset.path}
                      className="text-[11px] text-[#e0e0e6] truncate"
                    >
                      {logoAsset.fileName}
                    </span>
                  </div>
                  <div className="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      onClick={() => void handleUploadLogo()}
                      className="px-2 py-1 rounded bg-[#24242b] hover:bg-[#30303a] text-[#d6d6de] text-[10.5px] cursor-pointer"
                    >
                      Replace
                    </button>
                    <button
                      type="button"
                      onClick={() => setLogoAsset(null)}
                      title="Remove logo"
                      className="p-1 rounded bg-[#2d1d20] hover:bg-[#41262a] text-[#ffb4ba] cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              ) : (
                <button
                  type="button"
                  onClick={() => void handleUploadLogo()}
                  className="w-full flex items-center justify-center gap-1.5 py-1.5 px-3 rounded-lg bg-[#16161a] hover:bg-[#222228] border border-dashed border-[#3b3b45] text-[#c8c8d2] text-[11px] font-medium cursor-pointer"
                >
                  <ImagePlus className="w-3.5 h-3.5 text-[#75b8ff]" />
                  <span>Upload Optional Logo PNG</span>
                </button>
              )}
            </div>

            {/* Target Printer & Copies */}
            <div className="pt-2 border-t border-[#2c2c33] space-y-2">
              <div className="flex items-center justify-between gap-2">
                <label className="text-[11px] font-semibold text-[#e5e5ea]">
                  Printer & Fit
                </label>
                {printerName && (
                  <button
                    type="button"
                    onClick={() =>
                      chromaApi
                        .openPrinterDriverProperties(printerName)
                        .catch((err) => onStatusToast(String(err), true))
                    }
                    className="inline-flex items-center gap-1 text-[10px] text-[#8bc2ff] hover:underline cursor-pointer"
                  >
                    <SlidersHorizontal className="w-2.5 h-2.5" />
                    <span>Driver Settings</span>
                  </button>
                )}
              </div>

              <select
                value={printerName}
                onChange={(e) => setPrinterName(e.target.value)}
                title={printerName || "Select printer"}
                className="w-full px-2.5 py-1.5 rounded-lg bg-[#141417] border border-[#34343d] text-[#f0f0f4] text-[11px]"
              >
                {printers.length === 0 ? (
                  <option value="">No system printers detected</option>
                ) : (
                  printers.map((p) => (
                    <option key={p.name} value={p.name}>
                      {p.name}
                      {p.isDefault ? " (Default)" : ""}
                      {p.isOffline ? " [Offline]" : ""}
                    </option>
                  ))
                )}
              </select>

              <div className="grid grid-cols-[1fr_92px] gap-2">
                <select
                  value={fitMode}
                  onChange={(e) => setFitMode(e.target.value as PrintFitMode)}
                  className="px-2.5 py-1.5 rounded-lg bg-[#141417] border border-[#34343d] text-[#f0f0f4] text-[11px]"
                >
                  <option value="fill_borderless">Fill / Borderless</option>
                  <option value="fit">Fit Whole Page</option>
                </select>
                <label className="flex items-center justify-between gap-1.5 px-2.5 py-1.5 rounded-lg bg-[#141417] border border-[#34343d] text-[11px] text-[#c8c8d0]">
                  <span>Copies</span>
                  <input
                    type="number"
                    min={1}
                    max={20}
                    value={copies}
                    onChange={(e) =>
                      setCopies(Math.max(1, Number(e.target.value) || 1))
                    }
                    className="w-9 text-right bg-transparent text-white font-semibold tabular-nums"
                  />
                </label>
              </div>
            </div>
          </div>
        </div>

        {/* Footer Actions */}
        <div className="px-4 py-3 bg-[#17171a] border-t border-[#2f2f36] flex items-center justify-between gap-2 shrink-0">
          <span className="text-[10.5px] text-[#8f8f9b] truncate">
            Prints opaque 24-bit sRGB directly (bypasses photo 3D LUT grading)
          </span>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={onClose}
              className="px-3 py-1.5 rounded-lg bg-[#26262c] hover:bg-[#32323a] text-[#dcdce2] text-[11.5px] font-medium cursor-pointer"
            >
              Close
            </button>
            <button
              type="button"
              disabled={busySaving || !qrMatrix}
              onClick={() => void handleSavePng()}
              className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-[#252a34] hover:bg-[#303746] disabled:opacity-50 border border-[#3d475c] text-[#dbe7ff] text-[11.5px] font-semibold cursor-pointer"
            >
              {busySaving ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Download className="w-3.5 h-3.5" />
              )}
              <span>Save PNG</span>
            </button>
            <button
              type="button"
              disabled={busyPrinting || !qrMatrix || !printerName.trim()}
              onClick={() => void handlePrintCard()}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-50 text-white text-[11.5px] font-semibold cursor-pointer"
            >
              {busyPrinting ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Printer className="w-3.5 h-3.5" />
              )}
              <span>Print QR Card</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
