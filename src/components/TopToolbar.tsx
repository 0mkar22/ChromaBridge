import React, { useEffect, useRef, useState } from "react";
import {
  Aperture,
  Calendar,
  Check,
  ChevronDown,
  FolderOpen,
  HelpCircle,
  ImagePlus,
  Layers,
  MonitorPlay,
  Plus,
  Printer,
  Settings,
  Share2,
  Trash2,
} from "lucide-react";
import type {
  EventSession,
  GDriveUploadCounts,
  PrintQueueCounts,
  WorkspaceTab,
} from "../types/chroma";

interface TopToolbarProps {
  activeTab: WorkspaceTab;
  onSelectTab: (tab: WorkspaceTab) => void;
  liveStreamActive: boolean;
  canPrint: boolean;
  sessions: EventSession[];
  activeSession: EventSession | null;
  onSelectSession: (id: string | null) => void;
  onOpenNewSessionModal: () => void;
  onDeleteSession: (id: string) => void;
  onOpenPhoto: () => void;
  onOpenFolder: () => void;
  onOpenPrint: () => void;
  printQueueOpen: boolean;
  printQueueCounts: PrintQueueCounts;
  onTogglePrintQueue: () => void;
  guestDeliveryOpen: boolean;
  wifiRunning: boolean;
  gdriveConnected: boolean;
  gdriveEmail?: string;
  gdriveAutoUpload?: boolean;
  gdriveCounts: GDriveUploadCounts;
  onToggleGuestDelivery: () => void;
  liveWallOpen: boolean;
  onToggleLiveWall: () => void;
  onOpenShortcuts: () => void;
  onOpenSettings: () => void;
}

const MODE_TABS: Array<{ key: WorkspaceTab; label: string }> = [
  { key: "edit", label: "Edit" },
  { key: "reference", label: "Reference Match" },
  { key: "live", label: "Live Capture" },
  { key: "batch", label: "Batch" },
];

export const TopToolbar: React.FC<TopToolbarProps> = ({
  activeTab,
  onSelectTab,
  liveStreamActive,
  canPrint,
  sessions,
  activeSession,
  onSelectSession,
  onOpenNewSessionModal,
  onDeleteSession,
  onOpenPhoto,
  onOpenFolder,
  onOpenPrint,
  printQueueOpen,
  printQueueCounts,
  onTogglePrintQueue,
  guestDeliveryOpen,
  wifiRunning,
  gdriveConnected,
  gdriveEmail = "",
  gdriveAutoUpload = false,
  gdriveCounts,
  onToggleGuestDelivery,
  liveWallOpen,
  onToggleLiveWall,
  onOpenShortcuts,
  onOpenSettings,
}) => {
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenuOpen(false);
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [menuOpen]);

  return (
    <header className="h-[48px] flex items-center justify-between gap-2.5 px-3 bg-[#212121] border-b border-[#333333] shrink-0 select-none">
      {/* Left: Brand + Event Workspace Switcher + Open Photo / Open Folder */}
      <div className="flex items-center gap-2 min-w-0">
        <div className="flex items-center gap-1.5 pr-1.5 border-r border-[#333333] shrink-0">
          <div className="w-6 h-6 rounded bg-[#2680eb]/20 border border-[#2680eb]/60 flex items-center justify-center text-[#75b8ff]">
            <Aperture className="w-3.5 h-3.5" />
          </div>
          <span className="text-[12.5px] font-semibold tracking-tight text-[#f0f0f0] hidden xl:inline">
            ChromaBridge
          </span>
        </div>

        {/* Event Session Switcher Dropdown */}
        <div ref={menuRef} className="relative flex items-center gap-1 min-w-0">
          <button
            type="button"
            onClick={() => setMenuOpen((o) => !o)}
            title={
              activeSession
                ? `Active Event: ${activeSession.name} (${activeSession.date}) · ${activeSession.printCount} prints`
                : "Switch active Event Workspace (restores Output Folder, Look, Frame/QR, Printer & Print Counter)"
            }
            className="flex items-center gap-1.5 min-w-0 max-w-[245px] px-2.5 py-1.5 rounded-lg bg-[#17171a] hover:bg-[#1f1f24] border border-[#35353d] hover:border-[#4d4d59] text-left transition-colors cursor-pointer"
          >
            <Calendar className="w-3.5 h-3.5 text-[#75b8ff] shrink-0" />
            <span className="truncate text-[11.5px] font-medium text-[#ebebeb]">
              {activeSession ? activeSession.name : "No Active Event"}
            </span>
            {activeSession && (
              <span
                title={`${activeSession.printCount} completed prints in this event`}
                className="px-1.5 py-0.5 rounded bg-[#183b2c] border border-[#2a694e] text-[10.5px] font-semibold text-[#89f0c2] tabular-nums shrink-0"
              >
                Prints: {activeSession.printCount}
              </span>
            )}
            <ChevronDown className="w-3.5 h-3.5 text-[#9a9a9a] shrink-0" />
          </button>

          <button
            type="button"
            onClick={onOpenNewSessionModal}
            title="Create a new Event Session Workspace"
            className="flex items-center gap-1 px-2 py-1.5 rounded bg-[#2b2b2b] hover:bg-[#383838] border border-[#3f3f3f] text-[11px] font-medium text-[#e6e6e6] shrink-0 transition-colors cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5 text-[#75b8ff]" />
            <span className="hidden lg:inline">New Event</span>
          </button>

          {menuOpen && (
            <div className="absolute left-0 top-full mt-1.5 w-[320px] bg-[#202025] border border-[#3c3c45] rounded-xl shadow-[0_16px_42px_rgba(0,0,0,0.72)] z-50 overflow-hidden">
              <div className="px-3 py-2 bg-[#1a1a1a] border-b border-[#303030] flex items-center justify-between">
                <span className="text-[11px] font-semibold text-[#dcdcdc]">
                  Event Workspaces ({sessions.length})
                </span>
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    onOpenNewSessionModal();
                  }}
                  className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white text-[10.5px] font-semibold cursor-pointer"
                >
                  <Plus className="w-3 h-3" />
                  <span>New Event</span>
                </button>
              </div>

              <div className="max-h-[280px] overflow-y-auto divide-y divide-[#2c2c2c]">
                {sessions.length === 0 ? (
                  <div className="px-3 py-4 text-center text-[11px] text-[#a0a0a0]">
                    No saved events yet. Create an event to remember output
                    folders, looks, QR links, and print counts.
                  </div>
                ) : (
                  sessions.map((ev) => {
                    const isCurrent = activeSession?.id === ev.id;
                    return (
                      <div
                        key={ev.id}
                        className={`flex items-center justify-between gap-2 px-3 py-2 transition-colors ${
                          isCurrent
                            ? "bg-[#2680eb]/18"
                            : "hover:bg-[#2a2a2a]"
                        }`}
                      >
                        <button
                          type="button"
                          onClick={() => {
                            setMenuOpen(false);
                            onSelectSession(ev.id);
                          }}
                          className="flex-1 min-w-0 text-left cursor-pointer"
                        >
                          <div className="flex items-center gap-1.5">
                            {isCurrent && (
                              <Check className="w-3.5 h-3.5 text-[#75b8ff] shrink-0" />
                            )}
                            <span className="text-[11.5px] font-semibold text-[#f0f0f0] truncate">
                              {ev.name}
                            </span>
                          </div>
                          <div className="flex items-center gap-2 mt-0.5 text-[10px] text-[#a8a8a8] tabular-nums">
                            <span>{ev.date}</span>
                            <span>·</span>
                            <span className="text-[#89f0c2]">
                              {ev.printCount} prints
                            </span>
                            {ev.selectedPrinter && (
                              <>
                                <span>·</span>
                                <span className="truncate">
                                  {ev.selectedPrinter}
                                </span>
                              </>
                            )}
                          </div>
                        </button>

                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            onDeleteSession(ev.id);
                          }}
                          title={`Delete "${ev.name}"`}
                          className="p-1.5 rounded hover:bg-[#3d2326] text-[#a0a0a0] hover:text-[#ff9499] shrink-0 cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    );
                  })
                )}
              </div>

              {activeSession && (
                <div className="px-3 py-1.5 bg-[#1a1a1a] border-t border-[#303030]">
                  <button
                    type="button"
                    onClick={() => {
                      setMenuOpen(false);
                      onSelectSession(null);
                    }}
                    className="w-full text-left text-[10.5px] text-[#b0b0b0] hover:text-white py-0.5 cursor-pointer"
                  >
                    Detach from active event (free-edit mode)
                  </button>
                </div>
              )}
            </div>
          )}
        </div>

        <div className="h-5 w-px bg-[#333333] mx-0.5 shrink-0" />

        {/* File Open Buttons */}
        <button
          type="button"
          onClick={onOpenPhoto}
          title="Open single Photo or Camera RAW (.CR2, .CR3, .NEF, .ARW, .DNG, .JPG, .PNG, .TIF)"
          className="flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-[#2b2b2b] hover:bg-[#373737] border border-[#3d3d3d] text-[11.5px] font-medium text-[#ebebeb] shrink-0 transition-colors cursor-pointer"
        >
          <ImagePlus className="w-3.5 h-3.5 text-[#75b8ff]" />
          <span>Open Photo</span>
        </button>

        <button
          type="button"
          onClick={onOpenFolder}
          title="Open a photo or RAW folder into the filmstrip & Batch workspace"
          className="flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-[#2b2b2b] hover:bg-[#373737] border border-[#3d3d3d] text-[11.5px] font-medium text-[#ebebeb] shrink-0 transition-colors cursor-pointer"
        >
          <FolderOpen className="w-3.5 h-3.5 text-[#f5be7d]" />
          <span>Open Folder</span>
        </button>
      </div>

      {/* Center: 4 Workstation Mode Tabs */}
      <nav
        aria-label="Workstation Modes"
        className="flex items-center gap-1 p-1 rounded-md bg-[#161616] border border-[#303030] shrink-0"
      >
        {MODE_TABS.map(({ key, label }) => {
          const active = activeTab === key;
          const showLiveDot = key === "live" && liveStreamActive;
          return (
            <button
              key={key}
              type="button"
              onClick={() => onSelectTab(key)}
              className={`px-3 py-1 rounded text-[11.5px] font-medium transition-colors flex items-center gap-1.5 cursor-pointer ${
                active
                  ? "bg-[#2680eb] text-white shadow-[0_1px_3px_rgba(0,0,0,0.45)]"
                  : "text-[#b4b4b4] hover:text-[#f0f0f0] hover:bg-[#242424]"
              }`}
            >
              {showLiveDot && (
                <span
                  className={`w-1.5 h-1.5 rounded-full animate-pulse shrink-0 ${
                    active ? "bg-[#a2ffd2]" : "bg-[#2d9d78]"
                  }`}
                />
              )}
              <span>{label}</span>
            </button>
          );
        })}
      </nav>

      {/* Right: Live Wall, Guest Delivery, Quick Print, Print Queue & Preferences */}
      <div className="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          onClick={onToggleLiveWall}
          title="Launch or close borderless second-window Guest Live Wall for TV / Projector (F11 Fullscreen)"
          className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded border text-[11.5px] font-medium transition-colors cursor-pointer ${
            liveWallOpen
              ? "bg-[#3c265e]/55 border-[#7c53bd] text-[#ebd9ff]"
              : "bg-[#2b2b2b] hover:bg-[#383838] border-[#3d3d3d] text-[#ebebeb]"
          }`}
        >
          <MonitorPlay className="w-3.5 h-3.5 text-[#c79eff] shrink-0" />
          <span className="hidden 2xl:inline">
            {liveWallOpen ? "Live Wall On" : "Launch Live Wall"}
          </span>
        </button>

        <button
          type="button"
          onClick={onToggleGuestDelivery}
          title={
            gdriveConnected
              ? `Connected · ${gdriveEmail || "Google Drive"}${
                  gdriveAutoUpload ? " · Auto-Upload ON" : ""
                }${wifiRunning ? " · Wi-Fi Gallery Online" : ""}`
              : "Guest Delivery — Google Drive Auto-Upload, Offline Wi-Fi Gallery & Live Wall Settings"
          }
          className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-[11.5px] font-medium transition-colors cursor-pointer ${
            guestDeliveryOpen
              ? "bg-[#2680eb]/25 border-[#3f91f5] text-white"
              : gdriveCounts.failed > 0
              ? "bg-[#3d1f23] hover:bg-[#4c272c] border-[#823840] text-[#ffb8bc]"
              : "bg-[#27272c] hover:bg-[#34343b] border-[#3a3a42] text-[#ebebef]"
          }`}
        >
          <Share2 className="w-3.5 h-3.5 text-[#75b8ff] shrink-0" />
          <span className="hidden xl:inline">Delivery</span>
          {gdriveConnected && gdriveAutoUpload && gdriveCounts.failed === 0 && (
            <span className="hidden 2xl:inline px-1.5 py-0.2 rounded bg-[#183b2c] border border-[#2a694e] text-[9.5px] font-semibold text-[#89f0c2]">
              Auto-Upload ON
            </span>
          )}
          {(wifiRunning || gdriveConnected) && gdriveCounts.failed === 0 && (
            <span
              className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                gdriveCounts.uploading > 0
                  ? "bg-[#75b8ff] animate-pulse"
                  : "bg-[#2d9d78]"
              }`}
            />
          )}
          {gdriveCounts.uploading > 0 && (
            <span className="px-1.5 py-0.2 rounded-full bg-[#2680eb] text-white text-[10px] font-semibold tabular-nums">
              {gdriveCounts.uploading}
            </span>
          )}
          {gdriveCounts.failed > 0 && (
            <span className="px-1.5 py-0.2 rounded-full bg-[#d7373f] text-white text-[10px] font-semibold tabular-nums">
              {gdriveCounts.failed}
            </span>
          )}
        </button>

        <button
          type="button"
          disabled={!canPrint}
          onClick={onOpenPrint}
          title="Direct Print active photo (4×6, 5×7, 6×8, A4, Letter with Frame & QR)"
          className="flex items-center gap-1.5 px-2.5 py-1.5 rounded bg-[#2b2b2b] hover:bg-[#383838] disabled:opacity-40 border border-[#3d3d3d] text-[11.5px] font-medium text-[#ebebeb] transition-colors cursor-pointer"
        >
          <Printer className="w-3.5 h-3.5 text-[#89f0c2]" />
          <span className="hidden xl:inline">Print</span>
        </button>

        <button
          type="button"
          onClick={onTogglePrintQueue}
          title="Toggle Production Print Queue, Multi-Printer Load Balancing & Paper-Tray Tracker"
          className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded border text-[11.5px] font-medium transition-colors cursor-pointer ${
            printQueueOpen
              ? "bg-[#2680eb]/25 border-[#3f91f5] text-white"
              : printQueueCounts.failed > 0
              ? "bg-[#3d1f23] hover:bg-[#4c272c] border-[#823840] text-[#ffb8bc]"
              : "bg-[#2b2b2b] hover:bg-[#383838] border-[#3d3d3d] text-[#ebebeb]"
          }`}
        >
          <Layers className="w-3.5 h-3.5 text-[#75b8ff] shrink-0" />
          <span className="hidden xl:inline">Queue</span>
          {printQueueCounts.printing + printQueueCounts.queued > 0 && (
            <span className="px-1.5 py-0.2 rounded-full bg-[#2680eb] text-white text-[10px] font-semibold tabular-nums animate-pulse">
              {printQueueCounts.printing + printQueueCounts.queued}
            </span>
          )}
          {printQueueCounts.failed > 0 && (
            <span className="px-1.5 py-0.2 rounded-full bg-[#d7373f] text-white text-[10px] font-semibold tabular-nums">
              {printQueueCounts.failed} err
            </span>
          )}
        </button>

        <button
          type="button"
          onClick={onOpenShortcuts}
          title="Keyboard Shortcuts Cheat-Sheet (?)"
          className="p-1.5 rounded bg-[#2b2b2b] hover:bg-[#383838] border border-[#3d3d3d] text-[#c8c8c8] hover:text-white transition-colors cursor-pointer"
        >
          <HelpCircle className="w-4 h-4" />
        </button>

        <button
          type="button"
          onClick={onOpenSettings}
          title="Workstation Preferences (Optional AI Scene Vision Key & RAW Thread Pool)"
          className="p-1.5 rounded bg-[#2b2b2b] hover:bg-[#383838] border border-[#3d3d3d] text-[#c8c8c8] hover:text-white transition-colors cursor-pointer"
        >
          <Settings className="w-4 h-4" />
        </button>
      </div>
    </header>
  );
};
