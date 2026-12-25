import { useState } from "react";
import type { DiscoveredPeer, NetworkStatus, SelectedItemSummary } from "../types";
import { formatBytes, formatOsLabel } from "../format";
import { isAndroidNative } from "../api";
import {
  CloseIcon,
  FileIcon,
  FolderIcon,
  OsIcon,
  QrIcon,
  RefreshIcon,
  SendIcon,
  TextClipboardIcon,
} from "./Icons";

interface SendViewProps {
  peers: DiscoveredPeer[];
  network: NetworkStatus;
  loading: boolean;
  inspectingFiles: boolean;
  stagedItems: SelectedItemSummary[];
  errorMessage: string | null;
  statusMessage: string | null;
  onPickFilesToQueue: () => void;
  onPickFolderToQueue: () => void;
  onRemoveStagedItem: (id: string) => void;
  onClearStagedItems: () => void;
  onDropFilesToQueue: (paths: string[]) => void;
  onRefresh: () => void;
  onSendStagedToPeer: (peer: DiscoveredPeer) => void;
  onQuickSendFiles: (peer: DiscoveredPeer) => void;
  onQuickSendFolder: (peer: DiscoveredPeer) => void;
  onSendText: (peer: DiscoveredPeer) => void;
  onOpenManualConnect: () => void;
  onDroppedPathsToPeer: (peer: DiscoveredPeer, paths: string[]) => void;
}

export function SendView({
  peers,
  network,
  loading,
  inspectingFiles,
  stagedItems,
  errorMessage,
  statusMessage,
  onPickFilesToQueue,
  onPickFolderToQueue,
  onRemoveStagedItem,
  onClearStagedItems,
  onDropFilesToQueue,
  onRefresh,
  onSendStagedToPeer,
  onQuickSendFiles,
  onQuickSendFolder,
  onSendText,
  onOpenManualConnect,
  onDroppedPathsToPeer,
}: SendViewProps) {
  const [dragQueue, setDragQueue] = useState(false);
  const [dragPeerId, setDragPeerId] = useState<string | null>(null);
  const isAndroid = isAndroidNative();

  const totalStagedBytes = stagedItems.reduce((acc, item) => acc + item.size, 0);
  const totalStagedFiles = stagedItems.reduce((acc, item) => acc + item.file_count, 0);
  const hasFolder = stagedItems.some((item) => item.is_dir);

  return (
    <div className="send-layout">
      {errorMessage && (
        <div className="banner danger" role="alert">
          <span>{errorMessage}</span>
        </div>
      )}

      {statusMessage && (
        <div className="banner info" role="status" aria-live="polite">
          <span>{statusMessage}</span>
        </div>
      )}

      {/* Step 1: Muatan Kirim */}
      <section aria-labelledby="staging-heading">
        <div className="section-header">
          <div>
            <h2 id="staging-heading" className="section-title">
              1. Muatan yang Akan Dikirim
            </h2>
            <p className="section-subtitle">
              Pilih satu atau beberapa file terlebih dahulu, lalu ketuk perangkat penerima di bawah.
            </p>
          </div>
          {stagedItems.length > 0 && (
            <button
              type="button"
              className="btn btn-compact btn-ghost"
              onClick={onClearStagedItems}
            >
              Kosongkan
            </button>
          )}
        </div>

        <div
          className={`card staged-dropzone ${dragQueue ? "drag-over" : ""}`}
          onDragOver={(e) => {
            e.preventDefault();
            setDragQueue(true);
          }}
          onDragLeave={() => setDragQueue(false)}
          onDrop={(e) => {
            e.preventDefault();
            setDragQueue(false);
            const dropped: string[] = [];
            for (const f of Array.from(e.dataTransfer.files)) {
              const p = (f as File & { path?: string }).path;
              if (p) dropped.push(p);
            }
            if (dropped.length > 0) {
              onDropFilesToQueue(dropped);
            }
          }}
        >
          <div className="staging-toolbar">
            <button
              type="button"
              className={`btn ${stagedItems.length === 0 ? "btn-primary" : ""}`}
              onClick={onPickFilesToQueue}
              disabled={inspectingFiles}
            >
              <FileIcon size={16} />
              {inspectingFiles ? "Memuat file..." : "Pilih File"}
            </button>

            {!isAndroid && (
              <button
                type="button"
                className="btn"
                onClick={onPickFolderToQueue}
                disabled={inspectingFiles}
                title="Folder dikirim dengan streaming langsung tanpa membuat arsip ZIP sementara"
              >
                <FolderIcon size={16} />
                Pilih Folder
              </button>
            )}

            <span className="staging-hint">
              {isAndroid
                ? "Bisa pilih beberapa file sekaligus dari galeri, dokumen, atau Unduhan."
                : "Atau tarik & lepas file/folder langsung ke kotak ini."}
            </span>
          </div>

          {stagedItems.length > 0 ? (
            <div className="staged-list-wrap">
              <ul className="staged-list" aria-label="Daftar file siap kirim">
                {stagedItems.map((item) => (
                  <li key={item.id} className="staged-item">
                    <div className="staged-item-main">
                      <span className="staged-icon" aria-hidden="true">
                        {item.is_dir ? <FolderIcon size={16} /> : <FileIcon size={16} />}
                      </span>
                      <div style={{ minWidth: 0 }}>
                        <div className="staged-item-name">{item.name}</div>
                        <div className="staged-item-meta">
                          <span className="mono-tabular">{formatBytes(item.size)}</span>
                          {item.is_dir && (
                            <span className="badge-inline">
                              {item.file_count} file · Streaming langsung
                            </span>
                          )}
                        </div>
                      </div>
                    </div>
                    <button
                      type="button"
                      className="btn btn-icon btn-ghost"
                      onClick={() => onRemoveStagedItem(item.id)}
                      aria-label={`Hapus ${item.name} dari antrean`}
                    >
                      <CloseIcon size={15} />
                    </button>
                  </li>
                ))}
              </ul>

              <div className="staged-summary">
                <span>
                  <strong className="mono-tabular">{stagedItems.length}</strong> item (
                  <span className="mono-tabular">{totalStagedFiles}</span> file) siap dikirim
                  {hasFolder ? " · Folder on-the-fly" : ""}
                </span>
                <span className="mono-tabular" style={{ fontWeight: 600 }}>
                  Total {formatBytes(totalStagedBytes)}
                </span>
              </div>
            </div>
          ) : (
            <div className="staged-empty">
              Belum ada file di antrean. Anda dapat memilih file di atas, atau langsung menekan
              tombol kirim pada perangkat tujuan di bawah.
            </div>
          )}
        </div>
      </section>

      {/* Step 2: Pilih Perangkat Penerima */}
      <section aria-labelledby="peers-heading">
        <div className="section-header">
          <div>
            <h2 id="peers-heading" className="section-title">
              2. Pilih Penerima di Jaringan Lokal
            </h2>
            <p className="section-subtitle">
              Perangkat yang membuka LANDrop pada Wi-Fi yang sama muncul otomatis.
            </p>
          </div>

          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button
              type="button"
              className="btn btn-compact"
              onClick={onOpenManualConnect}
            >
              <QrIcon size={15} />
              IP / Kode
            </button>
            <button
              type="button"
              className="btn btn-compact"
              onClick={onRefresh}
              disabled={loading}
              aria-label="Segarkan daftar perangkat lokal"
            >
              <RefreshIcon size={15} />
              {loading ? "Memindai..." : "Segarkan"}
            </button>
          </div>
        </div>

        {!network.online && (
          <div className="banner warning" role="status" style={{ marginBottom: 12 }}>
            <span>
              Wi-Fi lokal tidak terdeteksi. Hubungkan perangkat ke jaringan Wi-Fi yang sama agar
              penemuan otomatis aktif.
            </span>
          </div>
        )}

        {loading && peers.length === 0 ? (
          <div className="card" role="status" aria-live="polite">
            <p style={{ margin: 0, color: "var(--text-muted)" }}>
              Memindai perangkat LANDrop di jaringan lokal lewat mDNS dan UDP...
            </p>
          </div>
        ) : peers.length === 0 ? (
          <div className="card">
            <p style={{ margin: "0 0 6px", fontWeight: 600 }}>
              Belum ada perangkat penerima yang terdeteksi
            </p>
            <p style={{ margin: "0 0 12px", color: "var(--text-muted)", fontSize: "0.9rem" }}>
              Buka LANDrop di perangkat lain (tab Penerima) pada Wi-Fi yang sama. Jika Wi-Fi
              mengaktifkan AP Isolation, sambungkan langsung memakai Kode Ruang atau IP:Port.
            </p>
            <button type="button" className="btn btn-primary" onClick={onOpenManualConnect}>
              <QrIcon size={16} />
              Hubungkan lewat Kode Ruang atau IP
            </button>
          </div>
        ) : (
          <div className="peer-grid">
            {peers.map((peer) => {
              const isDragTarget = dragPeerId === peer.device_id;
              return (
                <article
                  key={peer.device_id}
                  className={`peer-card ${isDragTarget ? "drag-over" : ""}`}
                  onDragOver={(e) => {
                    e.preventDefault();
                    setDragPeerId(peer.device_id);
                  }}
                  onDragLeave={() => {
                    if (dragPeerId === peer.device_id) setDragPeerId(null);
                  }}
                  onDrop={(e) => {
                    e.preventDefault();
                    setDragPeerId(null);
                    const dropped: string[] = [];
                    for (const f of Array.from(e.dataTransfer.files)) {
                      const p = (f as File & { path?: string }).path;
                      if (p) dropped.push(p);
                    }
                    if (dropped.length > 0) {
                      onDroppedPathsToPeer(peer, dropped);
                    }
                  }}
                >
                  <div className="peer-card-top">
                    <div className="peer-identity">
                      <div className="peer-os-box">
                        <OsIcon os={peer.os} size={18} />
                      </div>
                      <div style={{ minWidth: 0 }}>
                        <div className="peer-name">{peer.alias}</div>
                        <div className="peer-meta">
                          <span
                            className={`status-dot online ${peer.is_new ? "peer-new" : ""}`}
                            aria-hidden="true"
                          />
                          <span>{formatOsLabel(peer.os)}</span>
                          <span className="peer-ip-tag">{peer.ip_short}</span>
                          {peer.source === "manual" && (
                            <span className="badge-inline">Langsung</span>
                          )}
                        </div>
                      </div>
                    </div>
                  </div>

                  <div className="peer-actions">
                    {stagedItems.length > 0 ? (
                      <button
                        type="button"
                        className="btn btn-primary btn-compact"
                        onClick={() => onSendStagedToPeer(peer)}
                      >
                        <SendIcon size={15} />
                        Kirim {stagedItems.length} Item
                      </button>
                    ) : (
                      <>
                        <button
                          type="button"
                          className="btn btn-primary btn-compact"
                          onClick={() => onQuickSendFiles(peer)}
                        >
                          <FileIcon size={15} />
                          Kirim File
                        </button>
                        {!isAndroid && (
                          <button
                            type="button"
                            className="btn btn-compact"
                            onClick={() => onQuickSendFolder(peer)}
                            title="Folder dikirim dengan streaming langsung tanpa membuat arsip ZIP sementara"
                          >
                            <FolderIcon size={15} />
                            Folder
                          </button>
                        )}
                      </>
                    )}
                    <button
                      type="button"
                      className="btn btn-compact"
                      onClick={() => onSendText(peer)}
                    >
                      <TextClipboardIcon size={15} />
                      Teks
                    </button>
                  </div>
                </article>
              );
            })}
          </div>
        )}

        <div style={{ marginTop: 10 }}>
          <button type="button" className="link-subtle" onClick={onOpenManualConnect}>
            <QrIcon size={15} />
            Perangkat tidak muncul? Hubungkan lewat QR atau Kode IP
          </button>
        </div>
      </section>
    </div>
  );
}
