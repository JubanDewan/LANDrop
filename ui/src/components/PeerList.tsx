import { useState } from "react";
import type { DiscoveredPeer, NetworkStatus } from "../types";
import { formatOsLabel } from "../format";
import {
  FileIcon,
  FolderIcon,
  OsIcon,
  QrIcon,
  RefreshIcon,
  TextClipboardIcon,
} from "./Icons";

interface PeerListProps {
  peers: DiscoveredPeer[];
  network: NetworkStatus;
  loading: boolean;
  errorMessage: string | null;
  onRefresh: () => void;
  onSendFiles: (peer: DiscoveredPeer) => void;
  onSendFolder: (peer: DiscoveredPeer) => void;
  onSendText: (peer: DiscoveredPeer) => void;
  onOpenFallback: () => void;
  onDroppedPaths: (peer: DiscoveredPeer, paths: string[]) => void;
}

export function PeerList({
  peers,
  network,
  loading,
  errorMessage,
  onRefresh,
  onSendFiles,
  onSendFolder,
  onSendText,
  onOpenFallback,
  onDroppedPaths,
}: PeerListProps) {
  const [dragPeerId, setDragPeerId] = useState<string | null>(null);

  return (
    <section aria-labelledby="peers-heading">
      <div className="section-header">
        <div>
          <h2 id="peers-heading" className="section-title">
            Perangkat Aktif di Jaringan Lokal
          </h2>
          <p className="section-subtitle">
            Pilih perangkat untuk mengirim file, folder streaming langsung, atau teks.
          </p>
        </div>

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

      {errorMessage && (
        <div className="banner danger" role="alert" style={{ marginBottom: 12 }}>
          <span>{errorMessage}</span>
        </div>
      )}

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
            Belum ada perangkat lain yang membuka LANDrop
          </p>
          <p style={{ margin: "0 0 12px", color: "var(--text-muted)", fontSize: "0.9rem" }}>
            Buka LANDrop di perangkat Windows atau Android lain dalam satu Wi-Fi. Jika jaringan
            mengaktifkan AP Isolation, sambungkan langsung lewat QR atau Kode IP.
          </p>
          <button type="button" className="btn btn-primary" onClick={onOpenFallback}>
            <QrIcon size={16} />
            Hubungkan lewat QR atau Kode IP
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
                    onDroppedPaths(peer, dropped);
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
                  <button
                    type="button"
                    className="btn btn-primary btn-compact"
                    onClick={() => onSendFiles(peer)}
                  >
                    <FileIcon size={15} />
                    Kirim File
                  </button>
                  <button
                    type="button"
                    className="btn btn-compact"
                    onClick={() => onSendFolder(peer)}
                    title="Folder dikirim dengan streaming langsung tanpa membuat arsip ZIP sementara"
                  >
                    <FolderIcon size={15} />
                    Folder
                  </button>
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
        <button type="button" className="link-subtle" onClick={onOpenFallback}>
          <QrIcon size={15} />
          Perangkat tidak muncul? Hubungkan lewat QR atau Kode IP
        </button>
      </div>
    </section>
  );
}
