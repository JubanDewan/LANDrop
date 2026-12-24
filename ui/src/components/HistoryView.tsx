import { useState } from "react";
import type { HistoryEntry } from "../types";
import { copyToClipboard, openInFileManager } from "../api";
import {
  formatBytes,
  formatOsLabel,
  formatTimeShort,
  groupHistoryByDay,
} from "../format";
import { CopyIcon, FolderIcon, ShieldCheckIcon } from "./Icons";

interface HistoryViewProps {
  entries: HistoryEntry[];
  onClearHistory: () => Promise<void>;
}

export function HistoryView({ entries, onClearHistory }: HistoryViewProps) {
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const groups = groupHistoryByDay(entries);

  const handleOpenFolder = async (path: string) => {
    setActionError(null);
    try {
      await openInFileManager(path);
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCopyText = async (id: string, text: string) => {
    try {
      await copyToClipboard(text);
      setCopiedId(id);
      setTimeout(() => setCopiedId(null), 1600);
    } catch {
      setActionError("Gagal menyalin teks ke clipboard.");
    }
  };

  return (
    <section aria-labelledby="history-heading">
      <div className="section-header">
        <div>
          <h2 id="history-heading" className="section-title">
            Riwayat Transfer
          </h2>
          <p className="section-subtitle">
            Tercatat lokal di perangkat Anda, dikelompokkan berdasarkan waktu.
          </p>
        </div>

        {entries.length > 0 && (
          <button
            type="button"
            className="btn btn-compact"
            onClick={() => void onClearHistory()}
          >
            Bersihkan Riwayat
          </button>
        )}
      </div>

      {actionError && (
        <div className="banner danger" role="alert" style={{ marginBottom: 12 }}>
          <span>{actionError}</span>
        </div>
      )}

      {groups.length === 0 ? (
        <div className="card">
          <p style={{ margin: "0 0 4px", fontWeight: 600 }}>Belum ada riwayat transfer</p>
          <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.9rem" }}>
            File, folder, atau teks yang dikirim dan diterima melalui LANDrop akan muncul di sini.
          </p>
        </div>
      ) : (
        groups.map((group) => (
          <div key={group.label} className="history-group">
            <h3 className="history-group-label">{group.label}</h3>
            <div className="history-list">
              {group.items.map((item) => {
                const isSend = item.direction === "send";
                return (
                  <div key={item.id} className="history-row">
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        gap: 12,
                        minWidth: 0,
                        flex: "1 1 260px",
                      }}
                    >
                      <span
                        className="history-dir"
                        aria-label={isSend ? "Kirim" : "Terima"}
                        title={isSend ? "Kirim" : "Terima"}
                      >
                        {isSend ? "↗" : "↙"}
                      </span>

                      <div style={{ minWidth: 0 }}>
                        <div
                          style={{
                            fontWeight: 600,
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                            whiteSpace: "nowrap",
                          }}
                        >
                          {item.title}
                        </div>
                        <div className="peer-meta">
                          <span>{isSend ? "Kirim ke" : "Terima dari"} {item.peer_name}</span>
                          <span>({formatOsLabel(item.peer_os)})</span>
                          <span className="mono-tabular">{formatBytes(item.total_size)}</span>
                          <span className="mono-tabular">
                            {formatTimeShort(item.timestamp_ms)}
                          </span>
                          {item.sha256_verified && item.status === "completed" && (
                            <span className="badge-inline verified">
                              <ShieldCheckIcon size={12} />
                              Terverifikasi
                            </span>
                          )}
                          {item.status === "cancelled" && (
                            <span className="badge-inline danger">Dibatalkan</span>
                          )}
                        </div>
                      </div>
                    </div>

                    <div style={{ display: "flex", gap: 8 }}>
                      {item.kind === "text" && item.text_content ? (
                        <button
                          type="button"
                          className="btn btn-compact"
                          onClick={() => void handleCopyText(item.id, item.text_content!)}
                        >
                          <CopyIcon />
                          {copiedId === item.id ? "Tersalin" : "Salin Teks"}
                        </button>
                      ) : (
                        item.save_path && (
                          <button
                            type="button"
                            className="btn btn-compact"
                            onClick={() => void handleOpenFolder(item.save_path!)}
                          >
                            <FolderIcon size={14} />
                            Buka Folder
                          </button>
                        )
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        ))
      )}
    </section>
  );
}
