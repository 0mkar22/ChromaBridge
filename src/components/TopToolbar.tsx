import React from "react";
import {
  Camera,
  FolderOpen,
  Pin,
  Printer,
  RefreshCw,
  Settings,
} from "lucide-react";
import type { PhotoshopStatus } from "../types/chroma";

interface TopToolbarProps {
  psStatus: PhotoshopStatus;
  busyGrabbing: boolean;
  alwaysOnTop: boolean;
  canPrint: boolean;
  onRefreshPs: () => void;
  onGrabCanvas: () => void;
  onOpenLocalFile: () => void;
  onOpenPrint: () => void;
  onTogglePin: () => void;
  onOpenSettings: () => void;
}

export const TopToolbar: React.FC<TopToolbarProps> = ({
  psStatus,
  busyGrabbing,
  alwaysOnTop,
  canPrint,
  onRefreshPs,
  onGrabCanvas,
  onOpenLocalFile,
  onOpenPrint,
  onTogglePin,
  onOpenSettings,
}) => {
  const statusDotColor = psStatus.running
    ? psStatus.hasDocument
      ? "bg-[#2d9d78]"
      : "bg-[#e68619]"
    : "bg-[#6e6e6e]";

  const statusText = psStatus.running
    ? psStatus.hasDocument
      ? `PS ${psStatus.version?.split(".")[0] ?? ""} · ${psStatus.docName ?? "Active Doc"}`
      : `PS ${psStatus.version?.split(".")[0] ?? ""} · No Doc`
    : "Standalone Mode";

  return (
    <header className="flex items-center justify-between gap-1.5 px-2.5 py-2 bg-[#232323] border-b border-[#333333] shrink-0">
      <button
        type="button"
        onClick={onRefreshPs}
        title="Click to refresh Adobe Photoshop connection status"
        className="flex items-center gap-1.5 min-w-0 px-2 py-1 rounded bg-[#191919] border border-[#333333] hover:border-[#4a4a4a] text-left transition-colors cursor-pointer"
      >
        <span className={`w-2 h-2 rounded-full shrink-0 ${statusDotColor}`} />
        <span className="truncate text-[11px] text-[#d6d6d6] font-medium max-w-[112px]">
          {statusText}
        </span>
      </button>

      <div className="flex items-center gap-1 shrink-0">
        <button
          type="button"
          onClick={onGrabCanvas}
          disabled={busyGrabbing}
          title="Export flattened sRGB proxy from the active Photoshop document"
          className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-50 text-white font-medium text-[11px] transition-colors cursor-pointer"
        >
          {busyGrabbing ? (
            <RefreshCw className="w-3.5 h-3.5 animate-spin" />
          ) : (
            <Camera className="w-3.5 h-3.5" />
          )}
          <span>Grab Canvas</span>
        </button>

        <button
          type="button"
          onClick={onOpenLocalFile}
          title="Open local photo or Camera RAW (.CR2, .CR3, .NEF, .ARW, .DNG, .JPG, .PNG, .TIF)"
          className="p-1.5 rounded bg-[#2c2c2c] hover:bg-[#383838] border border-[#3a3a3a] text-[#dcdcdc] transition-colors cursor-pointer"
        >
          <FolderOpen className="w-3.5 h-3.5" />
        </button>

        <button
          type="button"
          disabled={!canPrint}
          onClick={onOpenPrint}
          title="Direct Print active photo (4×6, 5×7, 6×8, A4, Letter with Frame & QR)"
          className="p-1.5 rounded bg-[#2c2c2c] hover:bg-[#383838] disabled:opacity-40 border border-[#3a3a3a] text-[#dcdcdc] transition-colors cursor-pointer"
        >
          <Printer className="w-3.5 h-3.5" />
        </button>

        <button
          type="button"
          onClick={onTogglePin}
          title={
            alwaysOnTop
              ? "Pinned Always-on-Top alongside Photoshop (click to unpin)"
              : "Pin window Always-on-Top alongside Photoshop"
          }
          className={`p-1.5 rounded border transition-colors cursor-pointer ${
            alwaysOnTop
              ? "bg-[#2680eb]/25 border-[#2680eb] text-[#6cb2ff]"
              : "bg-[#2c2c2c] hover:bg-[#383838] border-[#3a3a3a] text-[#b8b8b8]"
          }`}
        >
          <Pin className="w-3.5 h-3.5" />
        </button>

        <button
          type="button"
          onClick={onOpenSettings}
          title="ChromaBridge Settings (AI Vision Key, RAW Thread Pool, Photoshop Options)"
          className="p-1.5 rounded bg-[#2c2c2c] hover:bg-[#383838] border border-[#3a3a3a] text-[#b8b8b8] transition-colors cursor-pointer"
        >
          <Settings className="w-3.5 h-3.5" />
        </button>
      </div>
    </header>
  );
};
