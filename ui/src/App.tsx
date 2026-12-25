import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  AppSettings,
  AppSnapshot,
  ConflictPolicy,
  DiscoveredPeer,
  HistoryEntry,
  IncomingOfferEvent,
  OutgoingPathInput,
  ReceivedTextEvent,
  SelectedItemSummary,
  ThemeMode,
  TransferProgressEvent,
} from "./types";
import {
  cancelTransfer,
  clearHistory,
  connectManualPeer,
  dismissTransfer,
  exportReceivedFilesToAndroidDownloads,
  getAppSnapshot,
  hasAndroidDirectDownloadAccess,
  inspectSelectedPaths,
  isAndroidNative,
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
  syncAndroidStorageDir,
  syncAndroidSystemTheme,
  updateHistorySavePath,
  updateSettings,
} from "./api";
import { HeaderBar, type AppView } from "./components/HeaderBar";
import { buildDemoScene } from "./demoFixtures";
import { SendView } from "./components/SendView";
import { ReceiveView } from "./components/ReceiveView";
import { FallbackModal } from "./components/FallbackModal";
import { HandshakeModal } from "./components/HandshakeModal";
import { TransferTray } from "./components/TransferTray";
import {
  ReceivedTextCard,
  TextComposerModal,
} from "./components/TextComposerModal";
import { HistoryView } from "./components/HistoryView";
import { SettingsView } from "./components/SettingsView";

export function App() {
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [inspectingFiles, setInspectingFiles] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [activeView, setActiveView] = useState<AppView>("send");
  const [stagedItems, setStagedItems] = useState<SelectedItemSummary[]>([]);
  const [fallbackOpen, setFallbackOpen] = useState(false);
  const [fallbackInitialTab, setFallbackInitialTab] = useState<"receive" | "send">("send");
  const [textTarget, setTextTarget] = useState<DiscoveredPeer | null>(null);
  const [receivedTexts, setReceivedTexts] = useState<ReceivedTextEvent[]>([]);
  const [androidDirectAccess, setAndroidDirectAccess] = useState<boolean>(() =>
    hasAndroidDirectDownloadAccess()
  );

  const exportedTransferIdsRef = useRef<Set<string>>(new Set());

  const themeMode = snapshot?.settings.theme_mode ?? "system";

  useEffect(() => {
    const root = document.documentElement;
    if (themeMode === "system") {
      root.removeAttribute("data-theme");
    } else {
      root.setAttribute("data-theme", themeMode);
    }
    syncAndroidSystemTheme(themeMode);
  }, [themeMode]);

  useEffect(() => {
    if (!isAndroidNative()) return;

    const onAndroidStorage = (event: Event) => {
      const detail = (event as CustomEvent<{ direct?: boolean }>).detail;
      if (typeof detail?.direct === "boolean") {
        setAndroidDirectAccess(detail.direct);
      } else {
        setAndroidDirectAccess(hasAndroidDirectDownloadAccess());
      }
      void syncAndroidStorageDir()
        .then((snap) => setSnapshot(snap))
        .catch(() => {});
    };

    const onAndroidExportDone = (event: Event) => {
      const detail = (
        event as CustomEvent<{
          transferId?: string;
          publicDir?: string;
          error?: string;
        }>
      ).detail;
      if (!detail) return;
      if (detail.error) {
        setError(detail.error);
        return;
      }
      if (detail.transferId && detail.publicDir) {
        void updateHistorySavePath(detail.transferId, detail.publicDir).catch(() => {});
        setStatusMessage(`File diterima tersimpan di ${detail.publicDir}`);
      }
    };

    window.addEventListener("landrop-android-storage", onAndroidStorage);
    window.addEventListener("landrop-export-done", onAndroidExportDone);
    return () => {
      window.removeEventListener("landrop-android-storage", onAndroidStorage);
      window.removeEventListener("landrop-export-done", onAndroidExportDone);
    };
  }, []);

  const loadInitial = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const params = new URLSearchParams(window.location.search);
      if (!isTauriRuntime() && params.get("demo") === "1") {
        const scene = buildDemoScene(params.get("scene") || "peers-light");
        setSnapshot(scene.snapshot);
        setReceivedTexts(scene.receivedTexts);
        setStagedItems(scene.stagedItems);
        setActiveView(scene.activeView);
        setFallbackOpen(scene.fallbackOpen);
        return;
      }
      const snap = await getAppSnapshot();
      setSnapshot(snap);
      if (isAndroidNative()) {
        setAndroidDirectAccess(hasAndroidDirectDownloadAccess());
      }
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
      onTransferProgress: (evt) => {
        setSnapshot((prev) => {
          if (!prev) return prev;
          const rest = prev.active_transfers.filter(
            (t) => t.transfer_id !== evt.transfer_id
          );
          return { ...prev, active_transfers: [evt, ...rest] };
        });

        if (
          isAndroidNative() &&
          evt.direction === "receive" &&
          evt.phase === "completed" &&
          !exportedTransferIdsRef.current.has(evt.transfer_id)
        ) {
          exportedTransferIdsRef.current.add(evt.transfer_id);
          const toExport = evt.files
            .filter((f) => !f.skipped && Boolean(f.saved_path))
            .map((f) => ({
              savedPath: f.saved_path as string,
              relativePath: f.relative_path,
            }));
          if (toExport.length > 0) {
            exportReceivedFilesToAndroidDownloads(evt.transfer_id, toExport);
          }
        }
      },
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
      if (isAndroidNative()) {
        setAndroidDirectAccess(hasAndroidDirectDownloadAccess());
      }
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

  const stageInputs = async (inputs: OutgoingPathInput[]) => {
    if (inputs.length === 0) return;
    setInspectingFiles(true);
    setError(null);
    setStatusMessage(null);
    try {
      const summaries = await inspectSelectedPaths(inputs);
      setStagedItems((prev) => {
        const existingPaths = new Set(prev.map((item) => item.path));
        const additions = summaries.filter((item) => !existingPaths.has(item.path));
        return [...prev, ...additions];
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setInspectingFiles(false);
    }
  };

  const handlePickFilesToQueue = async () => {
    setError(null);
    setStatusMessage(null);
    try {
      const inputs = await pickFilesDialog();
      await stageInputs(inputs);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handlePickFolderToQueue = async () => {
    setError(null);
    setStatusMessage(null);
    try {
      const inputs = await pickFolderDialog();
      await stageInputs(inputs);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDropFilesToQueue = async (paths: string[]) => {
    await stageInputs(paths.map((p) => ({ path: p })));
  };

  const handleSendStagedToPeer = async (peer: DiscoveredPeer) => {
    if (stagedItems.length === 0) return;
    setError(null);
    setStatusMessage(null);
    try {
      const inputs: OutgoingPathInput[] = stagedItems.map((item) => ({
        path: item.path,
        display_name: item.name,
        size_hint: item.size,
      }));
      await sendFilesToPeer(peer.device_id, inputs);
      setStagedItems([]);
      setStatusMessage(`Mengirim ${inputs.length} item ke ${peer.alias}...`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleQuickSendFiles = async (peer: DiscoveredPeer) => {
    setError(null);
    setStatusMessage(null);
    try {
      const inputs = await pickFilesDialog();
      if (inputs.length === 0) return;
      await sendFilesToPeer(peer.device_id, inputs);
      setStatusMessage(`Mengirim ${inputs.length} file ke ${peer.alias}...`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleQuickSendFolder = async (peer: DiscoveredPeer) => {
    setError(null);
    setStatusMessage(null);
    try {
      const inputs = await pickFolderDialog();
      if (inputs.length === 0) return;
      await sendFilesToPeer(peer.device_id, inputs);
      setStatusMessage(`Mengirim folder ke ${peer.alias}...`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDroppedPathsToPeer = async (peer: DiscoveredPeer, paths: string[]) => {
    setError(null);
    setStatusMessage(null);
    try {
      await sendFilesToPeer(
        peer.device_id,
        paths.map((p) => ({ path: p }))
      );
      setStatusMessage(`Mengirim ${paths.length} item ke ${peer.alias}...`);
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

  const triggerPreviewStagedQueue = () => {
    setActiveView("send");
    setStagedItems([
      {
        id: "preview-stage-1",
        path: "C:/Contoh/Presentasi-Produk.pdf",
        name: "Presentasi-Produk.pdf",
        size: 18_400_000,
        is_dir: false,
        file_count: 1,
      },
      {
        id: "preview-stage-2",
        path: "C:/Contoh/Foto-Acara",
        name: "Foto-Acara",
        size: 142_600_000,
        is_dir: true,
        file_count: 12,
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
        stagedCount={stagedItems.length}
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
                onClick={triggerPreviewStagedQueue}
              >
                Uji Antrean Kirim
              </button>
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
        {activeView !== "receive" &&
          receivedTexts.map((txt) => (
            <ReceivedTextCard
              key={txt.id}
              item={txt}
              onDismiss={(id) =>
                setReceivedTexts((prev) => prev.filter((item) => item.id !== id))
              }
            />
          ))}

        {activeView === "send" && (
          <SendView
            peers={snapshot.peers}
            network={snapshot.network}
            loading={loading}
            inspectingFiles={inspectingFiles}
            stagedItems={stagedItems}
            errorMessage={error}
            statusMessage={statusMessage}
            onPickFilesToQueue={() => void handlePickFilesToQueue()}
            onPickFolderToQueue={() => void handlePickFolderToQueue()}
            onRemoveStagedItem={(id) =>
              setStagedItems((prev) => prev.filter((item) => item.id !== id))
            }
            onClearStagedItems={() => setStagedItems([])}
            onDropFilesToQueue={(paths) => void handleDropFilesToQueue(paths)}
            onRefresh={() => void handleRefresh()}
            onSendStagedToPeer={(peer) => void handleSendStagedToPeer(peer)}
            onQuickSendFiles={(peer) => void handleQuickSendFiles(peer)}
            onQuickSendFolder={(peer) => void handleQuickSendFolder(peer)}
            onSendText={(peer) => setTextTarget(peer)}
            onOpenManualConnect={() => {
              setFallbackInitialTab("send");
              setFallbackOpen(true);
            }}
            onDroppedPathsToPeer={(peer, paths) => void handleDroppedPathsToPeer(peer, paths)}
          />
        )}

        {activeView === "receive" && (
          <ReceiveView
            selfInfo={snapshot.self_info}
            network={snapshot.network}
            settings={snapshot.settings}
            qrSvg={snapshot.qr_svg}
            qrPayload={snapshot.qr_payload}
            receivedTexts={receivedTexts}
            androidDirectAccess={androidDirectAccess}
            loading={loading}
            onRefresh={() => void handleRefresh()}
            onDismissText={(id) =>
              setReceivedTexts((prev) => prev.filter((item) => item.id !== id))
            }
            onOpenSettings={() => setActiveView("settings")}
          />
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
            androidDirectAccess={androidDirectAccess}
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
        initialTab={fallbackInitialTab}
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
