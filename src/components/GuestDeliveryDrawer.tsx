import React, { useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Cloud,
  Copy,
  ExternalLink,
  FolderPlus,
  Loader2,
  LogOut,
  MonitorPlay,
  Printer,
  QrCode,
  RefreshCw,
  Share2,
  Wifi,
  X,
} from "lucide-react";
import { chromaApi } from "../lib/tauriClient";
import type {
  EventSession,
  GDriveQrLinkMode,
  GuestDeliveryConfig,
  GuestDeliveryStatusPayload,
  QrDeliverySource,
} from "../types/chroma";

interface GuestDeliveryDrawerProps {
  open: boolean;
  status: GuestDeliveryStatusPayload | null;
  activeSession: EventSession | null;
  liveWallOpen: boolean;
  onStatusChange: (next: GuestDeliveryStatusPayload) => void;
  onSessionUpdated: (updated: EventSession) => void;
  onEnableOverlayQr: () => void;
  onOpenEventQrCardModal: () => void;
  onToggleLiveWall: () => void;
  onClose: () => void;
  onStatusToast: (msg: string, isError?: boolean) => void;
}

export const GuestDeliveryDrawer: React.FC<GuestDeliveryDrawerProps> = ({
  open,
  status,
  activeSession,
  liveWallOpen,
  onStatusChange,
  onSessionUpdated,
  onEnableOverlayQr,
  onOpenEventQrCardModal,
  onToggleLiveWall,
  onClose,
  onStatusToast,
}) => {
  const [clientId, setClientId] = useState<string>("");
  const [clientSecret, setClientSecret] = useState<string>("");
  const [busyOAuth, setBusyOAuth] = useState<boolean>(false);
  const [busyFolder, setBusyFolder] = useState<boolean>(false);
  const [busyReplenish, setBusyReplenish] = useState<boolean>(false);
  const [busyRetryAll, setBusyRetryAll] = useState<boolean>(false);
  const [portDraft, setPortDraft] = useState<string>("8787");
  const [eventAlbumQrDataUrl, setEventAlbumQrDataUrl] = useState<string | null>(
    null
  );

  const activeAlbumUrl =
    status?.activeEventDriveFolderUrl ||
    (status?.activeEventDriveFolderId
      ? `https://drive.google.com/drive/folders/${status.activeEventDriveFolderId}`
      : null);

  useEffect(() => {
    if (!open || !status?.gdrive.connected || !activeAlbumUrl) {
      setEventAlbumQrDataUrl(null);
      return;
    }
    let cancelled = false;
    chromaApi
      .generateQrPreview({
        urlTemplate: activeAlbumUrl,
        sampleFileName: "EventAlbum.jpg",
        shotIndex: 1,
        sizePct: 14,
        fgHex: "#000000",
        bgHex: "#FFFFFF",
        quietModules: 2,
        roundedCard: true,
        ecLevel: "m",
      })
      .then((res) => {
        if (!cancelled) setEventAlbumQrDataUrl(res.dataUrl);
      })
      .catch(() => {
        if (!cancelled) setEventAlbumQrDataUrl(null);
      });
    return () => {
      cancelled = true;
    };
  }, [open, status?.gdrive.connected, activeAlbumUrl]);

  useEffect(() => {
    if (!open) return;
    chromaApi
      .getGuestDeliveryStatus()
      .then((s) => {
        onStatusChange(s);
        if (s.gdrive.clientId && !clientId) {
          setClientId(s.gdrive.clientId);
        }
        setPortDraft(String(s.config.wifiPort || 8787));
      })
      .catch(() => {});
  }, [open]);

  if (!open || !status) return null;

  const { config, gdrive, wifi } = status;

  const pushConfig = async (next: GuestDeliveryConfig) => {
    try {
      const updated = await chromaApi.updateGuestDeliveryConfig(next);
      onStatusChange(updated);
      if (next.qrSource !== "manual_template") {
        onEnableOverlayQr();
      }
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  const handleSelectQrSource = (src: QrDeliverySource) => {
    const next: GuestDeliveryConfig = {
      ...config,
      qrSource: src,
      gdriveAutoUpload:
        src === "google_drive" ? true : config.gdriveAutoUpload,
      wifiEnabled: src === "local_wifi" ? true : config.wifiEnabled,
    };
    void pushConfig(next);
  };

  const handleConnectGDrive = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusyOAuth(true);
    try {
      await chromaApi.startGDriveOAuth(clientId, clientSecret);
      setClientSecret("");
      const fresh = await chromaApi.getGuestDeliveryStatus();
      onStatusChange(fresh);
      onStatusToast(`Connected Google Drive (${fresh.gdrive.email})`);
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setBusyOAuth(false);
    }
  };

  const handleDisconnectGDrive = async () => {
    try {
      await chromaApi.disconnectGDrive();
      const fresh = await chromaApi.getGuestDeliveryStatus();
      onStatusChange(fresh);
      onStatusToast("Disconnected Google Drive");
    } catch (err) {
      onStatusToast(String(err), true);
    }
  };

  const handleCreateEventFolder = async () => {
    if (!activeSession) {
      onStatusToast(
        "Create or select an active Event Workspace in the top bar first.",
        true
      );
      return;
    }
    setBusyFolder(true);
    try {
      const updatedSess = await chromaApi.ensureEventGDriveFolder(
        activeSession.id,
        activeSession.name
      );
      onSessionUpdated(updatedSess);
      const fresh = await chromaApi.getGuestDeliveryStatus();
      onStatusChange(fresh);
      onStatusToast(
        `Linked public Drive folder "ChromaBridge Events/${activeSession.name}"`
      );
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setBusyFolder(false);
    }
  };

  const handleSelectExistingAppFolder = async (folderId: string) => {
    if (!activeSession) return;
    setBusyFolder(true);
    try {
      const updatedSess = await chromaApi.selectEventGDriveFolder(
        activeSession.id,
        folderId
      );
      onSessionUpdated(updatedSess);
      const fresh = await chromaApi.getGuestDeliveryStatus();
      onStatusChange(fresh);
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setBusyFolder(false);
    }
  };

  const handleReplenishPool = async () => {
    setBusyReplenish(true);
    try {
      const count = await chromaApi.replenishGDriveIdPool();
      const fresh = await chromaApi.getGuestDeliveryStatus();
      onStatusChange(fresh);
      onStatusToast(`Pre-fetched ${count} offline-ready Google Drive IDs`);
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setBusyReplenish(false);
    }
  };

  const handleRetryAllUploads = async () => {
    setBusyRetryAll(true);
    try {
      const count = await chromaApi.retryAllGDriveUploads();
      const fresh = await chromaApi.getGuestDeliveryStatus();
      onStatusChange(fresh);
      onStatusToast(`Queued ${count} pending upload(s) for immediate retry`);
    } catch (err) {
      onStatusToast(String(err), true);
    } finally {
      setBusyRetryAll(false);
    }
  };

  const handleApplyWifiPort = () => {
    const parsed = Number(portDraft);
    if (!Number.isFinite(parsed) || parsed < 1024 || parsed > 65535) {
      onStatusToast("Enter a valid TCP port between 1024 and 65535.", true);
      return;
    }
    void pushConfig({ ...config, wifiPort: Math.round(parsed) });
  };

  const copyText = (txt: string, label: string) => {
    navigator.clipboard
      .writeText(txt)
      .then(() => onStatusToast(`Copied ${label}`))
      .catch(() => {});
  };

  const pendingUploadCount =
    gdrive.counts.failed + gdrive.counts.queuedOffline;

  return (
    <div className="fixed inset-y-[48px] right-0 z-40 w-[404px] max-w-[96vw] bg-[#202020] border-l border-[#383838] shadow-[-12px_0_32px_rgba(0,0,0,0.68)] flex flex-col select-none">
      {/* Header */}
      <div className="px-3.5 py-2.5 bg-[#191919] border-b border-[#323232] flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <Share2 className="w-4 h-4 text-[#75b8ff] shrink-0" />
          <h2 className="text-[12.5px] font-semibold text-[#f0f0f0] truncate">
            Guest Delivery — Drive, Wi-Fi & Live Wall
          </h2>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="p-1 rounded hover:bg-[#2f2f2f] text-[#b0b0b0] hover:text-white cursor-pointer"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      <div className="flex-1 overflow-y-auto p-3 space-y-3 text-[11px]">
        {/* Active QR Code Destination */}
        <section className="rounded border border-[#343434] bg-[#1a1a1a] p-2.5 space-y-2">
          <div className="flex items-center gap-1.5 font-semibold text-[#ececec]">
            <QrCode className="w-3.5 h-3.5 text-[#f5be7d]" />
            <span>Printed & On-Screen QR Destination</span>
          </div>
          <div className="grid grid-cols-3 gap-1 bg-[#131313] p-1 rounded border border-[#2c2c2c]">
            {(
              [
                ["google_drive", "Google Drive"],
                ["local_wifi", "Offline Wi-Fi"],
                ["manual_template", "Manual URL"],
              ] as [QrDeliverySource, string][]
            ).map(([key, lbl]) => {
              const active = config.qrSource === key;
              return (
                <button
                  key={key}
                  type="button"
                  onClick={() => handleSelectQrSource(key)}
                  className={`py-1.5 px-2 rounded text-[10.5px] font-semibold transition-colors cursor-pointer ${
                    active
                      ? "bg-[#2680eb] text-white"
                      : "text-[#b0b0b0] hover:text-white hover:bg-[#222222]"
                  }`}
                >
                  {lbl}
                </button>
              );
            })}
          </div>
        </section>

        {/* 1. Google Drive v3 Cloud Delivery */}
        <section className="rounded border border-[#343434] bg-[#1a1a1a] p-2.5 space-y-2.5">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 font-semibold text-[#ececec]">
              <Cloud className="w-3.5 h-3.5 text-[#75b8ff]" />
              <span>Google Drive Auto-Upload</span>
            </div>
            <label className="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={config.gdriveAutoUpload}
                onChange={(e) =>
                  void pushConfig({
                    ...config,
                    gdriveAutoUpload: e.target.checked,
                  })
                }
                className="accent-[#2680eb]"
              />
              <span className="text-[10.5px] text-[#cfcfcf]">Auto-Upload</span>
            </label>
          </div>

          {gdrive.connected ? (
            <div className="space-y-2">
              <div className="flex items-center justify-between gap-2 px-2.5 py-2 rounded-lg bg-[#16271f] border border-[#2a5c44]">
                <div className="min-w-0">
                  <div
                    title={gdrive.email}
                    className="flex items-center gap-1.5 text-[#89f0c2] font-semibold text-[11px]"
                  >
                    <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate">{gdrive.email}</span>
                  </div>
                  <div className="text-[10px] text-[#a9d8c2] tabular-nums mt-0.5">
                    Per-Photo QR ID Pool: {gdrive.cachedIdCount} ready
                  </div>
                </div>
                <div className="flex items-center gap-1 shrink-0">
                  <button
                    type="button"
                    disabled={busyReplenish}
                    onClick={() => void handleReplenishPool()}
                    title="Pre-fetch 100 Google Drive file IDs for instant offline-safe QR stamping"
                    className="p-1.5 rounded-md bg-[#1e382c] hover:bg-[#274a3a] border border-[#35664f] text-[#b9f5d8] cursor-pointer"
                  >
                    <RefreshCw
                      className={`w-3 h-3 ${
                        busyReplenish ? "animate-spin" : ""
                      }`}
                    />
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleDisconnectGDrive()}
                    title="Disconnect Google Drive account"
                    className="flex items-center gap-1 px-2 py-1 rounded-md bg-[#342022] hover:bg-[#47292c] border border-[#6e3a3f] text-[#ffb8bc] text-[10px] font-medium cursor-pointer"
                  >
                    <LogOut className="w-3 h-3" />
                    <span>Disconnect</span>
                  </button>
                </div>
              </div>

              {gdrive.lastPoolError && (
                <div className="flex items-start gap-1.5 px-2.5 py-2 rounded-lg bg-[#351f17] border border-[#734128] text-[#ffcaa6] text-[10px] leading-snug">
                  <AlertTriangle className="w-3.5 h-3.5 text-[#ffad70] shrink-0 mt-0.5" />
                  <span className="break-words">
                    ID Pool Fetch Error: {gdrive.lastPoolError}
                  </span>
                </div>
              )}

              {/* Per-Event App-Managed Public Folder */}
              <div className="p-2 rounded bg-[#151515] border border-[#2d2d2d] space-y-1.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[10.5px] font-semibold text-[#dfdfdf]">
                    Event Folder (Public Anyone/Reader)
                  </span>
                  {status.activeEventDriveFolderUrl && (
                    <button
                      type="button"
                      onClick={() =>
                        void chromaApi.openExternalUrl(
                          status.activeEventDriveFolderUrl!
                        )
                      }
                      className="inline-flex items-center gap-1 text-[10px] text-[#8bc2ff] hover:underline cursor-pointer"
                    >
                      <span>Open in Drive</span>
                      <ExternalLink className="w-2.5 h-2.5" />
                    </button>
                  )}
                </div>

                {!activeSession ? (
                  <p className="text-[10px] text-[#ffb870]">
                    Create or select an Event Workspace in the top bar to link a
                    dedicated Google Drive event folder.
                  </p>
                ) : (
                  <div className="space-y-1.5">
                    <button
                      type="button"
                      disabled={busyFolder}
                      onClick={() => void handleCreateEventFolder()}
                      className="w-full flex items-center justify-center gap-1.5 py-1.5 px-2.5 rounded bg-[#1f3247] hover:bg-[#27405c] disabled:opacity-50 border border-[#385d85] text-[#d6eaff] font-semibold text-[10.5px] cursor-pointer"
                    >
                      {busyFolder ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <FolderPlus className="w-3.5 h-3.5 text-[#8bc2ff]" />
                      )}
                      <span className="truncate">
                        {status.activeEventDriveFolderId
                          ? `Linked: ChromaBridge Events / ${status.activeEventDriveFolderName}`
                          : `Create "ChromaBridge Events / ${activeSession.name}"`}
                      </span>
                    </button>

                    {gdrive.appFolders.length > 0 && (
                      <select
                        value={status.activeEventDriveFolderId ?? ""}
                        onChange={(e) =>
                          void handleSelectExistingAppFolder(e.target.value)
                        }
                        className="w-full px-2 py-1 rounded-md bg-[#181818] border border-[#363636] text-[#e2e2e2] text-[10.5px]"
                      >
                        <option value="">
                          Reuse an app-created event folder...
                        </option>
                        {gdrive.appFolders.map((f) => (
                          <option key={f.folderId} value={f.folderId}>
                            ChromaBridge Events / {f.folderName}
                          </option>
                        ))}
                      </select>
                    )}
                  </div>
                )}

                {/* Event Album QR Code & Printable Event QR Card Trigger */}
                {activeAlbumUrl && (
                  <div className="mt-2 pt-2 border-t border-[#28282f] flex items-center gap-2.5">
                    {eventAlbumQrDataUrl ? (
                      <img
                        src={eventAlbumQrDataUrl}
                        alt="Event Album QR"
                        className="w-16 h-16 rounded-md bg-white p-1 shrink-0 border border-[#35353f]"
                      />
                    ) : (
                      <div className="w-16 h-16 rounded-md bg-[#202026] border border-[#35353f] flex items-center justify-center shrink-0">
                        <QrCode className="w-6 h-6 text-[#6f6f7a]" />
                      </div>
                    )}
                    <div className="min-w-0 flex-1 space-y-1.5">
                      <div className="flex items-center justify-between gap-1">
                        <span className="text-[10.5px] font-semibold text-[#ededf2] truncate">
                          Event Album QR
                        </span>
                        <button
                          type="button"
                          onClick={() =>
                            copyText(activeAlbumUrl, "Event Album Drive link")
                          }
                          title={activeAlbumUrl}
                          className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#222229] hover:bg-[#2d2d36] border border-[#383842] text-[#cfd4e0] text-[9.5px] cursor-pointer shrink-0"
                        >
                          <Copy className="w-2.5 h-2.5" />
                          <span>Copy Link</span>
                        </button>
                      </div>
                      <button
                        type="button"
                        onClick={onOpenEventQrCardModal}
                        className="w-full flex items-center justify-center gap-1.5 py-1.5 px-2.5 rounded-md bg-[#2680eb] hover:bg-[#3892ff] text-white font-semibold text-[10.5px] cursor-pointer transition-colors"
                      >
                        <Printer className="w-3.5 h-3.5 shrink-0" />
                        <span className="truncate">Print Event QR Card</span>
                      </button>
                    </div>
                  </div>
                )}
              </div>

              {/* Instant QR Link Style */}
              <div className="space-y-1">
                <span className="text-[10.5px] text-[#cfcfcf] block">
                  Drive QR Link Mode
                </span>
                <select
                  value={config.gdriveLinkMode}
                  onChange={(e) =>
                    void pushConfig({
                      ...config,
                      gdriveLinkMode: e.target.value as GDriveQrLinkMode,
                    })
                  }
                  className="w-full px-2 py-1.5 rounded bg-[#151515] border border-[#363636] text-[#ebebeb] text-[10.5px]"
                >
                  <option value="file_view">
                    Per-Photo Preview Page (drive.google.com/file/d/.../view)
                  </option>
                  <option value="direct_download">
                    Per-Photo Direct Download (uc?export=download&id=...)
                  </option>
                  <option value="event_folder">
                    Shared Event Folder Album (drive.google.com/drive/folders/...)
                  </option>
                </select>
              </div>

              {/* Upload Queue Summary & Retry All */}
              <div className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded bg-[#151515] border border-[#2d2d2d] text-[10px] tabular-nums">
                <div className="flex items-center gap-2 text-[#cfcfcf]">
                  <span className="text-[#89f0c2]">
                    Uploaded: {gdrive.counts.uploaded}
                  </span>
                  <span>·</span>
                  <span>Active: {gdrive.counts.uploading}</span>
                  <span>·</span>
                  <span
                    className={
                      pendingUploadCount > 0 ? "text-[#ffb870] font-semibold" : ""
                    }
                  >
                    Pending/Retry: {pendingUploadCount}
                  </span>
                </div>
                {pendingUploadCount > 0 && (
                  <button
                    type="button"
                    disabled={busyRetryAll}
                    onClick={() => void handleRetryAllUploads()}
                    className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#2680eb] hover:bg-[#3892ff] text-white font-semibold cursor-pointer"
                  >
                    <RefreshCw
                      className={`w-2.5 h-2.5 ${
                        busyRetryAll ? "animate-spin" : ""
                      }`}
                    />
                    <span>Retry All Pending</span>
                  </button>
                )}
              </div>
            </div>
          ) : (
            <form onSubmit={handleConnectGDrive} className="space-y-2">
              <p className="text-[10px] text-[#a8a8a8] leading-relaxed">
                Enter your Google Cloud Desktop OAuth 2.0 credentials (scope:{" "}
                <code className="text-[#9cc9ff]">drive.file</code>). Tokens stay
                local on this workstation.
              </p>
              <input
                type="text"
                title={clientId || "Desktop OAuth Client ID"}
                placeholder="Desktop OAuth Client ID (....apps.googleusercontent.com)"
                value={clientId}
                onChange={(e) => setClientId(e.target.value)}
                className="w-full px-2.5 py-1.5 rounded-md bg-[#141414] border border-[#383838] text-[#efefef] text-[10.5px]"
              />
              <input
                type="password"
                placeholder={
                  gdrive.hasClientSecret
                    ? "Client Secret saved (leave blank or enter new)"
                    : "Desktop OAuth Client Secret"
                }
                value={clientSecret}
                onChange={(e) => setClientSecret(e.target.value)}
                className="w-full px-2.5 py-1.5 rounded bg-[#141414] border border-[#383838] text-[#efefef] text-[10.5px]"
              />
              <div className="flex items-center gap-1.5">
                <button
                  type="submit"
                  disabled={busyOAuth || gdrive.oauthInProgress}
                  className="flex-1 flex items-center justify-center gap-1.5 py-1.5 px-3 rounded bg-[#2680eb] hover:bg-[#3892ff] disabled:opacity-50 text-white font-semibold text-[11px] cursor-pointer"
                >
                  {busyOAuth || gdrive.oauthInProgress ? (
                    <>
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      <span>Waiting for Browser Sign-In...</span>
                    </>
                  ) : (
                    <>
                      <Cloud className="w-3.5 h-3.5" />
                      <span>Connect Google Drive</span>
                    </>
                  )}
                </button>
                {(busyOAuth || gdrive.oauthInProgress) && (
                  <button
                    type="button"
                    onClick={() => void chromaApi.cancelGDriveOAuth()}
                    className="px-2.5 py-1.5 rounded bg-[#362022] hover:bg-[#492a2d] border border-[#6e3a3f] text-[#ffb8bc] text-[10.5px] cursor-pointer"
                  >
                    Cancel
                  </button>
                )}
              </div>
            </form>
          )}
        </section>

        {/* 2. Offline Local Wi-Fi Sharing Server */}
        <section className="rounded border border-[#343434] bg-[#1a1a1a] p-2.5 space-y-2">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 font-semibold text-[#ececec]">
              <Wifi className="w-3.5 h-3.5 text-[#89f0c2]" />
              <span>Offline Local Wi-Fi Gallery Server</span>
            </div>
            <label className="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={wifi.running}
                onChange={(e) =>
                  void pushConfig({
                    ...config,
                    wifiEnabled: e.target.checked,
                  })
                }
                className="accent-[#2680eb]"
              />
              <span
                className={`text-[10.5px] font-semibold ${
                  wifi.running ? "text-[#89f0c2]" : "text-[#a8a8a8]"
                }`}
              >
                {wifi.running ? "Online" : "Off"}
              </span>
            </label>
          </div>

          <div className="grid grid-cols-[1fr_92px] gap-1.5">
            <select
              value={config.wifiHostOverride}
              onChange={(e) =>
                void pushConfig({
                  ...config,
                  wifiHostOverride: e.target.value,
                })
              }
              className="px-2 py-1 rounded bg-[#141414] border border-[#363636] text-[#ebebeb] text-[10.5px]"
            >
              <option value="">
                Auto LAN IP ({wifi.detectedLanIp})
              </option>
              {wifi.availableLanIps.map((ip) => (
                <option key={ip} value={ip}>
                  Bind QR Host: {ip}
                </option>
              ))}
            </select>

            <div className="flex items-center gap-1">
              <input
                type="number"
                min={1024}
                max={65535}
                value={portDraft}
                onChange={(e) => setPortDraft(e.target.value)}
                onBlur={handleApplyWifiPort}
                className="w-full px-2 py-1 rounded bg-[#141414] border border-[#363636] text-[#ebebeb] text-[10.5px] tabular-nums"
              />
            </div>
          </div>

          <label className="flex items-center gap-1.5 text-[10.5px] text-[#d0d0d0] cursor-pointer">
            <input
              type="checkbox"
              checked={config.wifiEnableGallery}
              onChange={(e) =>
                void pushConfig({
                  ...config,
                  wifiEnableGallery: e.target.checked,
                })
              }
              className="accent-[#2680eb]"
            />
            <span>
              Serve active-session Event Gallery at <code>/</code> (hides
              rejected shots)
            </span>
          </label>

          {wifi.running && (
            <div className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded bg-[#14241d] border border-[#295742] text-[10.5px]">
              <span className="text-[#9ef0c6] font-medium truncate tabular-nums">
                {wifi.baseUrl} ({wifi.sharedPhotoCount} shared)
              </span>
              <div className="flex items-center gap-1 shrink-0">
                <button
                  type="button"
                  onClick={() => copyText(wifi.baseUrl, "Wi-Fi gallery URL")}
                  title="Copy Wi-Fi URL"
                  className="p-1 rounded bg-[#1e382c] hover:bg-[#284b3b] text-[#c4f7dd] cursor-pointer"
                >
                  <Copy className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => void chromaApi.openExternalUrl(wifi.baseUrl)}
                  title="Open Local Wi-Fi Gallery in Browser"
                  className="p-1 rounded bg-[#1e382c] hover:bg-[#284b3b] text-[#c4f7dd] cursor-pointer"
                >
                  <ExternalLink className="w-3 h-3" />
                </button>
              </div>
            </div>
          )}
        </section>

        {/* 3. Borderless Second-Window Guest Live Wall */}
        <section className="rounded border border-[#343434] bg-[#1a1a1a] p-2.5 space-y-2">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 font-semibold text-[#ececec]">
              <MonitorPlay className="w-3.5 h-3.5 text-[#c79eff]" />
              <span>Guest Live Wall (TV / Projector Window)</span>
            </div>
            <button
              type="button"
              onClick={onToggleLiveWall}
              className={`px-2.5 py-1 rounded text-[10.5px] font-semibold cursor-pointer ${
                liveWallOpen
                  ? "bg-[#3b2124] hover:bg-[#4f2b2f] border border-[#7c3b42] text-[#ffc0c4]"
                  : "bg-[#2680eb] hover:bg-[#3892ff] text-white"
              }`}
            >
              {liveWallOpen ? "Close Live Wall" : "Launch Live Wall"}
            </button>
          </div>

          <input
            type="text"
            placeholder={
              activeSession
                ? `Wall Title (defaults to "${activeSession.name}")`
                : "Custom Event Title for TV Live Wall"
            }
            value={config.liveWall.eventTitle}
            onChange={(e) =>
              void pushConfig({
                ...config,
                liveWall: {
                  ...config.liveWall,
                  eventTitle: e.target.value,
                },
              })
            }
            className="w-full px-2.5 py-1.5 rounded bg-[#141414] border border-[#363636] text-[#efefef] text-[10.5px]"
          />

          <div className="flex items-center justify-between gap-2 text-[10.5px] text-[#d2d2d2]">
            <label className="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={config.liveWall.showLogoBadge}
                onChange={(e) =>
                  void pushConfig({
                    ...config,
                    liveWall: {
                      ...config.liveWall,
                      showLogoBadge: e.target.checked,
                    },
                  })
                }
                className="accent-[#2680eb]"
              />
              <span>Show Logo Badge</span>
            </label>

            <label className="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={config.liveWall.showQrCard}
                onChange={(e) =>
                  void pushConfig({
                    ...config,
                    liveWall: {
                      ...config.liveWall,
                      showQrCard: e.target.checked,
                    },
                  })
                }
                className="accent-[#2680eb]"
              />
              <span>Show Corner QR Card</span>
            </label>
          </div>

          <div className="grid grid-cols-2 gap-2 pt-0.5 text-[10px] text-[#bdbdbd]">
            <label className="flex items-center justify-between gap-1.5 bg-[#141414] px-2 py-1 rounded border border-[#2f2f2f]">
              <span>Idle Slideshow</span>
              <input
                type="number"
                min={10}
                max={300}
                value={config.liveWall.idleSlideshowTimeoutSec}
                onChange={(e) =>
                  void pushConfig({
                    ...config,
                    liveWall: {
                      ...config.liveWall,
                      idleSlideshowTimeoutSec: Number(e.target.value) || 20,
                    },
                  })
                }
                className="w-11 text-right bg-transparent text-[#efefef] font-semibold tabular-nums"
              />
              <span>s</span>
            </label>

            <label className="flex items-center justify-between gap-1.5 bg-[#141414] px-2 py-1 rounded border border-[#2f2f2f]">
              <span>Slide Hold</span>
              <input
                type="number"
                min={3}
                max={60}
                value={config.liveWall.slideshowIntervalSec}
                onChange={(e) =>
                  void pushConfig({
                    ...config,
                    liveWall: {
                      ...config.liveWall,
                      slideshowIntervalSec: Number(e.target.value) || 6,
                    },
                  })
                }
                className="w-11 text-right bg-transparent text-[#efefef] font-semibold tabular-nums"
              />
              <span>s</span>
            </label>
          </div>
        </section>
      </div>
    </div>
  );
};
