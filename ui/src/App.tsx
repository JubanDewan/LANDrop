import { useCallback, useEffect, useMemo, useState } from "react";
import type {
  AppSettings,
  AppSnapshot,
  ConflictPolicy,
  DiscoveredPeer,
  HistoryEntry,
  IncomingOfferEvent,
  ReceivedTextEvent,
  ThemeMode,
  TransferProgressEvent,
} from "./types";
import {
  cancelTransfer,
  clearHistory,
  connectManualPeer,
  dismissTransfer,
  getAppSnapshot,
  isTauriRuntime,
  openInFileManager,
  pickFilesDialog,
  pickFolderDialog,
  refreshNetworkAndPeers,
  respondToOffer,
  resumeTransfer,
  sendFilesToPeer,
  sendTextToPeer,
  subscribeEvents,
  updateSettings,
} from "./api";
import { HeaderBar, type AppView } from "./components/HeaderBar";
import { buildDemoScene } from "./demoFixtures";
import { PeerList } from "./components/PeerList";
import { FallbackModal } from "./components/FallbackModal";
import { HandshakeModal } from "./components/HandshakeModal";
import { TransferTray } from "./components/TransferTray";
import {
  ReceivedTextCard,
  TextComposerModal,
} from "./components/TextComposerModal";
import { HistoryView } from "./components/HistoryView";
import { SettingsView } from "./components/SettingsView";
import { QrIcon, ShieldCheckIcon } from "./components/Icons";

export function App() {
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [activeView, setActiveView] = useState<AppView>("send");
  const [fallbackOpen, setFallbackOpen] = useState(false);
  const [textTarget, setTextTarget] = useState<DiscoveredPeer | null>(null);
  const [receivedTexts, setReceivedTexts] = useState<ReceivedTextEvent[]>([]);

  const themeMode = snapshot?.settings.theme_mode ?? "system";

  useEffect(() => {
    const root = document.documentElement;
    if (themeMode === "system") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", themeMode);
    }
  }, [themeMode]);

  const loadInitial = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const params = new URLSearchParams(window.location.search);
      if (!isTauriRuntime() && params.get("demo") === "1") {
        const scene = buildDemoScene(params.get("scene") || "peers-light");
        setSnapshot(scene.snapshot);
        setReceivedTexts(scene.receivedTexts);
        setActiveView(scene.activeView);
        setFallbackOpen(scene.fallbackOpen);
        return;
      }
      const snap = await getAppSnapshot();
      setSnapshot(snap);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadInitial();
    let unsub = () => {};
    void subscribeEvents({
      onPeersUpdated: (peers) =>
        setSnapshot((prev) => (prev ? { ...prev, peers } : prev)),
      onIncomingOffer: (offer) =>
        setSnapshot((prev) => {
          if (!prev) return prev;
          const exists = prev.pending_offers.some(
            (o) => o.offer.transfer_id === offer.offer.transfer_id
          );
          if (exists) return prev;
          return { ...prev, pending_offers: [...prev.pending_offers, offer] };
        }),
      onOfferResolved: (transferId) =>
        setSnapshot((prev) =>
          prev
            ? {
                ...prev,
                pending_offers: prev.pending_offers.filter(
                  (o) => o.offer.transfer_id !== transferId
                ),
              }
            : prev
        ),
      onTransferProgress: (evt) =>
        setSnapshot((prev) => {
          if (!prev) return prev;
          const rest = prev.active_transfers.filter(
            (t) => t.transfer_id !== evt.transfer_id
          );
          return { ...prev, active_transfers: [evt, ...rest] };
        }),
      onTextReceived: (evt) =>
        setReceivedTexts((prev) => [evt, ...prev.filter((t) => t.id !== evt.id)]),
      onHistoryUpdated: (history: HistoryEntry[]) =>
        setSnapshot((prev) => (prev ? { ...prev, history } : prev)),
      onSnapshotUpdated: (next) => setSnapshot(next),
    }).then((fn) => {
      unsub = fn;
    });

    return () => unsub();
  }, [loadInitial]);

  const handleRefresh = async () => {
    setLoading(true);
    setError(null);
    try {
      const snap = await refreshNetworkAndPeers();
      setSnapshot(snap);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  const handleChangeTheme = async (mode: ThemeMode) => {
    if (!snapshot) return;
    const updated = await updateSettings({
      ...snapshot.settings,
      theme_mode: mode,
    });
    setSnapshot(updated);
  };

  const handleSaveSettings = async (next: AppSettings) => {
    const updated = await updateSettings(next);
    setSnapshot(updated);
  };

  const handleSendFiles = async (peer: DiscoveredPeer) => {
    setError(null);
    try {
      const paths = await pickFilesDialog();
      if (paths.length === 0) return;
      await sendFilesToPeer(peer.device_id, paths);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSendFolder = async (peer: DiscoveredPeer) => {
    setError(null);
    try {
      const paths = await pickFolderDialog();
      if (paths.length === 0) return;
      await sendFilesToPeer(peer.device_id, paths);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDroppedPaths = async (peer: DiscoveredPeer, paths: string[]) => {
    setError(null);
    try {
      await sendFilesToPeer(peer.device_id, paths);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleConnectManual = async (input: string) => {
    const peer = await connectManualPeer(input);
    setSnapshot((prev) => {
      if (!prev) return prev;
      const rest = prev.peers.filter((p) => p.device_id !== peer.device_id);
      return { ...prev, peers: [peer, ...rest] };
    });
  };

  const handleRespondOffer = async (
    transferId: string,
    accepted: boolean,
    conflictPolicy: ConflictPolicy,
    perFilePolicy: Record<string, ConflictPolicy>
  ) => {
    await respondToOffer(transferId, accepted, conflictPolicy, perFilePolicy);
    setSnapshot((prev) =>
      prev
        ? {
            ...prev,
            pending_offers: prev.pending_offers.filter(
              (o) => o.offer.transfer_id !== transferId
            ),
          }
        : prev
    );
  };

  const handleSendText = async (peer: DiscoveredPeer, text: string) => {
    await sendTextToPeer(peer.device_id, text);
  };

  const handleResume = async (transferId: string) => {
    await resumeTransfer(transferId);
  };

  const handleCancel = async (transferId: string) => {
    await cancelTransfer(transferId);
    setSnapshot((prev) =>
      prev
        ? {
            ...prev,
            active_transfers: prev.active_transfers.map((t) =>
              t.transfer_id === transferId
                ? {
                    ...t,
                    phase: "cancelled",
                    resumable: false,
                    error_message: "Transfer dibatalkan",
                  }
                : t
            ),
          }
        : prev
    );
  };

  const handleDismissTransfer = async (transferId: string) => {
    await dismissTransfer(transferId);
    setSnapshot((prev) =>
      prev
        ? {
            ...prev,
            active_transfers: prev.active_transfers.filter(
              (t) => t.transfer_id !== transferId
            ),
          }
        : prev
    );
  };

  const handleClearHistory = async () => {
    await clearHistory();
    setSnapshot((prev) => (prev ? { ...prev, history: [] } : prev));
  };

  // Explicit browser-only UI preview helpers (never shown in native Tauri runtime or ?demo=1 capture)
  const isDemoCapture =
    typeof window !== "undefined" &&
    new URLSearchParams(window.location.search).get("demo") === "1";
  const isBrowserPreview = !isTauriRuntime() && !isDemoCapture;

  const triggerPreviewOffer = (lowSpace: boolean) => {
    const sampleOffer: IncomingOfferEvent = {
      offer: {
        transfer_id: `preview-offer-${Date.now()}`,
        sender: {
          device_id: "preview-android",
          alias: "[Pratinjau] Pixel-Android",
          os: "android",
          ip: "192.168.1.24",
          port: 53317,
          fingerprint: "preview-fp",
          room_code: "PRVW24",
          protocol_version: "1.0",
        },
        kind: "folder",
        root_name: "Arsip-Foto",
        items: [
          {
            id: "f1",
            relative_path: "Arsip-Foto/laporan.pdf",
            file_name: "laporan.pdf",
            size: 120 * 1024 * 1024,
            is_dir: false,
            compress_on_the_fly: true,
          },
          {
            id: "f2",
            relative_path: "Arsip-Foto/rekaman.mp4",
            file_name: "rekaman.mp4",
            size: lowSpace ? 6_420_000_000 : 840 * 1024 * 1024,
            is_dir: false,
            compress_on_the_fly: false,
          },
        ],
        total_size: lowSpace ? 6_540_000_000 : 960 * 1024 * 1024,
        file_count: 2,
        folder_count: 1,
        text_preview: null,
        timeout_secs: 30,
      },
      verification_code: "482 917",
      available_disk_bytes: lowSpace ? 2_100_000_000 : 48_000_000_000,
      insufficient_space: lowSpace,
      conflicting_files: lowSpace ? [] : ["Arsip-Foto/laporan.pdf"],
      expires_at_ms: Date.now() + 30_000,
    };
    setSnapshot((prev) =>
      prev ? { ...prev, pending_offers: [sampleOffer] } : prev
    );
  };

  const triggerPreviewDisconnectTray = () => {
    const sampleTx: TransferProgressEvent = {
      transfer_id: "preview-tx-resume",
      direction: "send",
      peer_name: "[Pratinjau] Pixel-Android",
      peer_os: "android",
      peer_ip: "192.168.1.24",
      kind: "folder",
      title: "Arsip-Foto",
      phase: "paused_disconnected",
      bytes_transferred: 5_136_000_000,
      total_bytes: 6_420_000_000,
      percent: 80,
      speed_bytes_per_sec: 0,
      eta_seconds: null,
      current_file: "rekaman.mp4",
      files: [
        {
          file_id: "f1",
          relative_path: "Arsip-Foto/laporan.pdf",
          size: 120_000_000,
          bytes_transferred: 120_000_000,
          sha256_verified: true,
          sha256: "verified",
          skipped: false,
          saved_path: null,
        },
        {
          file_id: "f2",
          relative_path: "Arsip-Foto/rekaman.mp4",
          size: 6_300_000_000,
          bytes_transferred: 5_016_000_000,
          sha256_verified: false,
          sha256: null,
          skipped: false,
          saved_path: null,
        },
      ],
      verification_code: "482 917",
      error_message: "Wi-Fi terputus sementara",
      resumable: true,
      save_dir: null,
      on_the_fly_folder: true,
      parallel_streams: 4,
    };
    setSnapshot((prev) =>
      prev ? { ...prev, active_transfers: [sampleTx] } : prev
    );
  };

  const triggerPreviewTextCard = () => {
    setReceivedTexts([
      {
        id: `preview-txt-${Date.now()}`,
        sender_name: "[Pratinjau] Laptop-Studio",
        sender_os: "windows",
        sender_ip: "192.168.1.18",
        text: "Catatan rapat hari ini dan tautan dokumentasi: https://example.org/docs",
        urls: ["https://example.org/docs"],
        timestamp_ms: Date.now(),
      },
    ]);
  };

  const currentOffer = useMemo(
    () => snapshot?.pending_offers[0] ?? null,
    [snapshot?.pending_offers]
  );

  if (!snapshot) {
    return (
      <div className="app-shell">
        <main className="app-main" role="status">
          <div className="card">
            {error ? (
              <p style={{ margin: 0, color: "var(--danger)" }}>
                Gagal memuat LANDrop: {error}
              </p>
            ) : (
              <p style={{ margin: 0, color: "var(--text-muted)" }}>
                Menyiapkan mesin transfer TLS dan penemuan perangkat lokal...
              </p>
            )}
          </div>
        </main>
      </div>
    );
  }

  return (
    <div className="app-shell">
      <a href="#main-content" className="skip-link">
        Langsung ke konten utama
      </a>

      <HeaderBar
        selfInfo={snapshot.self_info}
        network={snapshot.network}
        activeView={activeView}
        onSelectView={setActiveView}
        historyCount={snapshot.history.length}
      />

      {isBrowserPreview && (
        <div className="preview-bar" role="region" aria-label="Bilah pratinjau browser">
          <div className="preview-bar-inner">
            <span>
              <strong>[Pratinjau UI Browser]</strong> Runtime native Tauri belum aktif; jaringan
              LAN dimatikan.
            </span>
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
              <button
                type="button"
                className="btn btn-compact"
                onClick={() => triggerPreviewOffer(false)}
              >
                Uji Modal Handshake
              </button>
              <button
                type="button"
                className="btn btn-compact"
                onClick={() => triggerPreviewOffer(true)}
              >
                Uji Disk Penuh
              </button>
              <button
                type="button"
                className="btn btn-compact"
                onClick={triggerPreviewDisconnectTray}
              >
                Uji Putus 80%
              </button>
              <button
                type="button"
                className="btn btn-compact"
                onClick={triggerPreviewTextCard}
              >
                Uji Teks Masuk
              </button>
            </div>
          </div>
        </div>
      )}

      <main
        id="main-content"
        className={`app-main ${snapshot.active_transfers.length > 0 ? "has-tray" : ""}`}
      >
        {receivedTexts.map((txt) => (
          <ReceivedTextCard
            key={txt.id}
            item={txt}
            onDismiss={(id) =>
              setReceivedTexts((prev) => prev.filter((item) => item.id !== id))
            }
          />
        ))}

        {activeView === "send" && (
          <div className="workspace-grid">
            <PeerList
              peers={snapshot.peers}
              network={snapshot.network}
              loading={loading}
              errorMessage={error}
              onRefresh={() => void handleRefresh()}
              onSendFiles={(peer) => void handleSendFiles(peer)}
              onSendFolder={(peer) => void handleSendFolder(peer)}
              onSendText={(peer) => setTextTarget(peer)}
              onOpenFallback={() => setFallbackOpen(true)}
              onDroppedPaths={(peer, paths) => void handleDroppedPaths(peer, paths)}
            />

            <aside aria-label="Identitas dan akses cepat perangkat ini">
              <div className="card">
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 8,
                    marginBottom: 10,
                  }}
                >
                  <h2 className="section-title" style={{ fontSize: "0.95rem" }}>
                    Akses Perangkat Ini
                  </h2>
                  <span className="badge-inline verified">
                    <ShieldCheckIcon size={12} />
                    TLS 1.3
                  </span>
                </div>

                <div className="card-subtle" style={{ marginBottom: 12 }}>
                  <div className="field-hint">Kode Ruang</div>
                  <div className="sas-code" style={{ marginTop: 2 }}>
                    {snapshot.self_info.room_code}
                  </div>
                  <div
                    className="mono-tabular"
                    style={{ fontSize: "0.84rem", color: "var(--text-muted)", marginTop: 4 }}
                  >
                    {snapshot.self_info.ip}:{snapshot.self_info.port}
                  </div>
                </div>

                <p
                  style={{
                    margin: "0 0 12px",
                    fontSize: "0.86rem",
                    color: "var(--text-muted)",
                  }}
                >
                  File ditransfer langsung lewat jaringan lokal secara chunked streaming (
                  <span className="mono-tabular">{snapshot.settings.chunk_size_kb} KB</span> ·{" "}
                  <span className="mono-tabular">{snapshot.settings.parallel_streams} jalur</span>)
                  dan diverifikasi SHA-256 tanpa internet.
                </p>

                <button
                  type="button"
                  className="btn"
                  style={{ width: "100%" }}
                  onClick={() => setFallbackOpen(true)}
                >
                  <QrIcon size={16} />
                  Tampilkan QR / Hubungkan Manual
                </button>
              </div>
            </aside>
          </div>
        )}

        {activeView === "history" && (
          <HistoryView
            entries={snapshot.history}
            onClearHistory={handleClearHistory}
          />
        )}

        {activeView === "settings" && (
          <SettingsView
            settings={snapshot.settings}
            selfInfo={snapshot.self_info}
            onSaveSettings={handleSaveSettings}
            onChangeTheme={handleChangeTheme}
          />
        )}
      </main>

      <TransferTray
        transfers={snapshot.active_transfers}
        onResume={(id) => void handleResume(id)}
        onCancel={(id) => void handleCancel(id)}
        onDismiss={(id) => void handleDismissTransfer(id)}
        onOpenFolder={(path) => void openInFileManager(path)}
      />

      <FallbackModal
        open={fallbackOpen}
        selfInfo={snapshot.self_info}
        qrSvg={snapshot.qr_svg}
        qrPayload={snapshot.qr_payload}
        onClose={() => setFallbackOpen(false)}
        onConnectManual={handleConnectManual}
      />

      <HandshakeModal
        offerEvent={currentOffer}
        defaultConflictPolicy={snapshot.settings.default_conflict_policy}
        onRespond={(tid, acc, pol, perFile) =>
          void handleRespondOffer(tid, acc, pol, perFile)
        }
      />

      <TextComposerModal
        peer={textTarget}
        onClose={() => setTextTarget(null)}
        onSubmit={handleSendText}
      />
    </div>
  );
}

export default App;
