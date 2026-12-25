import { useState } from "react";
import type { TransferProgressEvent } from "../types";
import { formatBytes, formatEta, formatSpeed } from "../format";
import { AlertIcon, CloseIcon, FolderIcon, ShieldCheckIcon } from "./Icons";

interface TransferTrayProps {
  transfers: TransferProgressEvent[];
  onResume: (transferId: string) => void;
  onCancel: (transferId: string) => void;
  onDismiss: (transferId: string) => void;
  onOpenFolder: (path: string) => void;
}

export function TransferTray({
  transfers,
  onResume,
  onCancel,
  onDismiss,
  onOpenFolder,
}: TransferTrayProps) {
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});

  if (transfers.length === 0) return null;

  const toggleExpand = (id: string) => {
    setExpandedIds((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  return (
    <aside className="transfer-tray" aria-label="Status transfer aktif">
      <div className="transfer-tray-inner">
        {transfers.map((tx) => {
          const isWarning =
            tx.phase === "paused_disconnected" || tx.phase === "reconnecting";
          const isSuccess = tx.phase === "completed";
          const isDanger = tx.phase === "failed" || tx.phase === "cancelled";
          const isActive =
            tx.phase === "pending_approval" ||
            tx.phase === "transferring" ||
            tx.phase === "verifying_sha256" ||
            isWarning;
          const expanded = Boolean(expandedIds[tx.transfer_id]);

          const cardClass = [
            "transfer-card",
            isWarning ? "state-warning" : "",
            isSuccess ? "state-success" : "",
            isDanger ? "state-danger" : "",
          ]
            .filter(Boolean)
            .join(" ");

          const fillClass = [
            "progress-fill",
            isWarning ? "warning" : "",
            isSuccess ? "success" : "",
            isDanger ? "danger" : "",
          ]
            .filter(Boolean)
            .join(" ");

          const dirLabel = tx.direction === "send" ? "Mengirim ke" : "Menerima dari";

          return (
            <div key={tx.transfer_id} className={cardClass} role="status" aria-live="polite">
              <div className="transfer-header">
                <div style={{ minWidth: 0, flex: "1 1 240px" }}>
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: 8,
                      flexWrap: "wrap",
                    }}
                  >
                    {tx.on_the_fly_folder && <FolderIcon size={15} />}
                    <strong
                      style={{
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                      }}
                    >
                      {tx.title}
                    </strong>
                    <span style={{ color: "var(--text-muted)", fontSize: "0.84rem" }}>
                      {dirLabel} {tx.peer_name}
                    </span>
                    {tx.on_the_fly_folder && (
                      <span className="badge-inline">Streaming langsung</span>
                    )}
                    {(tx.parallel_streams ?? 1) > 1 && (
                      <span className="badge-inline mono-tabular">
                        {tx.parallel_streams} jalur paralel
                      </span>
                    )}
                    {tx.phase === "verifying_sha256" && (
                      <span className="badge-inline">Memverifikasi SHA-256...</span>
                    )}
                    {tx.phase === "completed" && (
                      <span className="badge-inline verified">
                        <ShieldCheckIcon size={13} />
                        Terverifikasi
                      </span>
                    )}
                  </div>

                  {tx.phase === "pending_approval" && (
                    <div className="transfer-telemetry">
                      Menunggu persetujuan penerima · Kode TLS:{" "}
                      <strong>{tx.verification_code ?? "-"}</strong>
                    </div>
                  )}

                  {tx.phase === "transferring" && (
                    <div className="transfer-telemetry">
                      {formatSpeed(tx.speed_bytes_per_sec)} · Sisa {formatEta(tx.eta_seconds)} ·{" "}
                      {formatBytes(tx.bytes_transferred)} / {formatBytes(tx.total_bytes)} (
                      {Math.round(tx.percent)}%)
                    </div>
                  )}

                  {tx.phase === "verifying_sha256" && (
                    <div className="transfer-telemetry">
                      Memverifikasi SHA-256... · {formatBytes(tx.total_bytes)}
                    </div>
                  )}

                  {tx.phase === "paused_disconnected" && (
                    <div className="transfer-telemetry" style={{ display: "flex", alignItems: "center", gap: 6 }}>
                      <AlertIcon size={14} />
                      <span>
                        Koneksi terputus di {Math.round(tx.percent)}% (offset tersimpan:{" "}
                        {formatBytes(tx.bytes_transferred)} / {formatBytes(tx.total_bytes)})
                      </span>
                    </div>
                  )}

                  {tx.phase === "reconnecting" && (
                    <div className="transfer-telemetry" style={{ display: "flex", alignItems: "center", gap: 6 }}>
                      <AlertIcon size={14} />
                      <span>
                        Koneksi terputus di {Math.round(tx.percent)}% (offset tersimpan) · Mencoba
                        menyambung ulang...
                      </span>
                    </div>
                  )}

                  {tx.phase === "completed" && (
                    <div className="transfer-telemetry">
                      Selesai · {formatBytes(tx.total_bytes)} · Integritas SHA-256 cocok
                    </div>
                  )}

                  {(tx.phase === "failed" || tx.phase === "cancelled") && (
                    <div className="transfer-telemetry" style={{ color: "var(--danger)" }}>
                      {tx.error_message ||
                        (tx.phase === "cancelled" ? "Transfer dibatalkan" : "Transfer gagal")}
                    </div>
                  )}
                </div>

                <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                  {tx.files.length > 0 && (
                    <button
                      type="button"
                      className="btn btn-compact btn-ghost"
                      aria-expanded={expanded}
                      onClick={() => toggleExpand(tx.transfer_id)}
                    >
                      {expanded ? "Ringkas" : `Detail (${tx.files.length})`}
                    </button>
                  )}

                  {isWarning && tx.resumable && tx.direction === "send" && (
                    <button
                      type="button"
                      className="btn btn-compact btn-primary"
                      onClick={() => onResume(tx.transfer_id)}
                    >
                      Lanjutkan
                    </button>
                  )}

                  {isActive && (
                    <button
                      type="button"
                      className="btn btn-compact"
                      onClick={() => onCancel(tx.transfer_id)}
                    >
                      Batalkan
                    </button>
                  )}

                  {isSuccess && tx.save_dir && (
                    <button
                      type="button"
                      className="btn btn-compact"
                      onClick={() => onOpenFolder(tx.save_dir!)}
                    >
                      Buka Folder
                    </button>
                  )}

                  {!isActive && (
                    <button
                      type="button"
                      className="btn btn-icon btn-ghost"
                      aria-label={`Tutup panel status ${tx.title}`}
                      onClick={() => onDismiss(tx.transfer_id)}
                    >
                      <CloseIcon size={15} />
                    </button>
                  )}
                </div>
              </div>

              <div
                className="progress-track"
                role="progressbar"
                aria-label={`Progres ${tx.title}`}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(tx.percent)}
              >
                <div className={fillClass} style={{ width: `${tx.percent}%` }} />
              </div>

              {expanded && tx.files.length > 0 && (
                <div className="transfer-files-list">
                  {tx.files.map((f) => {
                    const pct =
                      f.size === 0
                        ? 100
                        : Math.min(100, Math.round((f.bytes_transferred / f.size) * 100));
                    return (
                      <div key={f.file_id} className="transfer-file-row">
                        <span
                          style={{
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                            whiteSpace: "nowrap",
                            minWidth: 0,
                          }}
                        >
                          {f.relative_path}
                        </span>
                        <span
                          className="mono-tabular"
                          style={{
                            color: f.sha256_verified ? "var(--success)" : "var(--text-muted)",
                            flexShrink: 0,
                            display: "inline-flex",
                            alignItems: "center",
                            gap: 6,
                          }}
                        >
                          {formatBytes(f.bytes_transferred)} / {formatBytes(f.size)} ({pct}%)
                          {f.skipped && " · Dilewati"}
                          {f.sha256_verified && !f.skipped && <ShieldCheckIcon size={13} />}
                        </span>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </aside>
  );
}
