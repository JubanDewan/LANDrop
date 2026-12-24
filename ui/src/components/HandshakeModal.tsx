import { useEffect, useState } from "react";
import type { ConflictPolicy, IncomingOfferEvent } from "../types";
import { formatBytes, formatOsLabel } from "../format";
import { AlertIcon, FolderIcon, OsIcon, ShieldCheckIcon } from "./Icons";

interface HandshakeModalProps {
  offerEvent: IncomingOfferEvent | null;
  defaultConflictPolicy: ConflictPolicy;
  onRespond: (
    transferId: string,
    accepted: boolean,
    conflictPolicy: ConflictPolicy,
    perFilePolicy: Record<string, ConflictPolicy>
  ) => void;
}

export function HandshakeModal({
  offerEvent,
  defaultConflictPolicy,
  onRespond,
}: HandshakeModalProps) {
  const [showFiles, setShowFiles] = useState(false);
  const [policy, setPolicy] = useState<ConflictPolicy>(defaultConflictPolicy);
  const [applyAll, setApplyAll] = useState(true);
  const [remainingMs, setRemainingMs] = useState(30000);

  useEffect(() => {
    setPolicy(defaultConflictPolicy);
    setShowFiles(false);
    setApplyAll(true);
  }, [offerEvent?.offer.transfer_id, defaultConflictPolicy]);

  useEffect(() => {
    if (!offerEvent) return;
    const update = () => {
      setRemainingMs(Math.max(0, offerEvent.expires_at_ms - Date.now()));
    };
    update();
    const timer = window.setInterval(update, 150);
    return () => window.clearInterval(timer);
  }, [offerEvent]);

  useEffect(() => {
    if (!offerEvent) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onRespond(offerEvent.offer.transfer_id, false, policy, {});
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [offerEvent, policy, onRespond]);

  if (!offerEvent) return null;

  const { offer, verification_code, available_disk_bytes, insufficient_space, conflicting_files } =
    offerEvent;
  const totalTimeoutMs = Math.max(1000, offer.timeout_secs * 1000);
  const ratioPct = Math.max(0, Math.min(100, (remainingMs / totalTimeoutMs) * 100));
  const remainingSecs = Math.ceil(remainingMs / 1000);

  const regularItems = offer.items.filter((i) => !i.is_dir);
  const summaryParts: string[] = [];
  if (offer.folder_count > 0) summaryParts.push(`${offer.folder_count} Folder`);
  if (offer.file_count > 0) summaryParts.push(`${offer.file_count} File`);
  const summaryText = `${summaryParts.join(" & ") || "File"} · Total ${formatBytes(
    offer.total_size
  )}`;

  const handleAccept = () => {
    if (insufficient_space) return;
    const perFile: Record<string, ConflictPolicy> = {};
    if (!applyAll) {
      for (const item of regularItems) {
        if (conflicting_files.includes(item.relative_path)) {
          perFile[item.id] = policy;
        }
      }
    }
    onRespond(offer.transfer_id, true, policy, perFile);
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="handshake-title"
    >
      <div className="modal-panel">
        <div
          className="modal-countdown-bar"
          role="progressbar"
          aria-label="Sisa waktu persetujuan transfer"
          aria-valuemin={0}
          aria-valuemax={offer.timeout_secs}
          aria-valuenow={remainingSecs}
        >
          <div
            className="modal-countdown-fill"
            style={{ width: `${ratioPct}%` }}
          />
        </div>

        <div className="modal-content">
          <div className="modal-header">
            <div className="peer-identity">
              <div className="peer-os-box">
                <OsIcon os={offer.sender.os} size={18} />
              </div>
              <div>
                <h2 id="handshake-title" className="modal-title">
                  Permintaan Masuk dari {offer.sender.alias}
                </h2>
                <p className="section-subtitle">
                  {formatOsLabel(offer.sender.os)} ·{" "}
                  <span className="mono-tabular">{offer.sender.ip}</span> · Sisa{" "}
                  <span className="mono-tabular">{remainingSecs} dtk</span>
                </p>
              </div>
            </div>
          </div>

          <div className="sas-box">
            <div>
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  gap: 6,
                  fontSize: "0.82rem",
                  color: "var(--text-muted)",
                }}
              >
                <ShieldCheckIcon size={15} />
                <span>Kode Verifikasi TLS</span>
              </div>
              <div style={{ fontSize: "0.78rem", color: "var(--text-muted)", marginTop: 2 }}>
                Cocokkan 6 digit ini dengan layar pengirim
              </div>
            </div>
            <div className="sas-code" aria-label={`Kode verifikasi ${verification_code}`}>
              {verification_code}
            </div>
          </div>

          <div className="card-subtle" style={{ marginBottom: 12 }}>
            <div
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                gap: 8,
                flexWrap: "wrap",
              }}
            >
              <div style={{ display: "flex", alignItems: "center", gap: 8, fontWeight: 600 }}>
                {offer.folder_count > 0 && <FolderIcon size={16} />}
                <span className="mono-tabular">{summaryText}</span>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                {offer.folder_count > 0 && (
                  <span className="badge-inline">Streaming langsung</span>
                )}
                <button
                  type="button"
                  className="btn btn-compact btn-ghost"
                  aria-expanded={showFiles}
                  onClick={() => setShowFiles((v) => !v)}
                >
                  {showFiles ? "Tutup daftar" : "Lihat daftar file"}
                </button>
              </div>
            </div>

            {showFiles && (
              <ul
                style={{
                  margin: "10px 0 0",
                  padding: "10px 0 0",
                  listStyle: "none",
                  borderTop: "1px solid var(--border)",
                  maxHeight: 160,
                  overflowY: "auto",
                  display: "flex",
                  flexDirection: "column",
                  gap: 6,
                }}
              >
                {regularItems.map((item) => (
                  <li
                    key={item.id}
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      gap: 10,
                      fontSize: "0.84rem",
                    }}
                  >
                    <span
                      style={{
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                      }}
                    >
                      {item.relative_path}
                    </span>
                    <span className="mono-tabular" style={{ color: "var(--text-muted)", flexShrink: 0 }}>
                      {formatBytes(item.size)}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </div>

          {insufficient_space && (
            <div className="banner danger" role="alert" style={{ marginBottom: 12 }}>
              <AlertIcon size={18} />
              <div>
                <strong>Penyimpanan tidak mencukupi.</strong> Ruang penyimpanan tersisa{" "}
                <span className="mono-tabular">{formatBytes(available_disk_bytes)}</span> (dibutuhkan{" "}
                <span className="mono-tabular">{formatBytes(offer.total_size)}</span>). Kosongkan
                ruang terlebih dahulu.
              </div>
            </div>
          )}

          {!insufficient_space && conflicting_files.length > 0 && (
            <fieldset
              style={{
                border: "1px solid var(--warning-border)",
                background: "var(--warning-bg)",
                borderRadius: "var(--radius-sm)",
                padding: 12,
                margin: "0 0 12px",
              }}
            >
              <legend
                style={{
                  fontWeight: 600,
                  fontSize: "0.86rem",
                  color: "var(--warning-text)",
                  padding: "0 6px",
                }}
              >
                Bentrok Nama File ({conflicting_files.length} file sudah ada)
              </legend>

              <div className="radio-group" style={{ marginTop: 6 }}>
                <label className={`radio-option ${policy === "keep_both" ? "selected" : ""}`}>
                  <input
                    type="radio"
                    name="conflict-policy"
                    checked={policy === "keep_both"}
                    onChange={() => setPolicy("keep_both")}
                  />
                  <span>
                    <strong>Simpan Keduanya</strong> (otomatis beri nomor, aman)
                  </span>
                </label>

                <label className={`radio-option ${policy === "overwrite" ? "selected" : ""}`}>
                  <input
                    type="radio"
                    name="conflict-policy"
                    checked={policy === "overwrite"}
                    onChange={() => setPolicy("overwrite")}
                  />
                  <span>
                    <strong>Timpa</strong> file lama yang sudah ada
                  </span>
                </label>

                <label className={`radio-option ${policy === "skip" ? "selected" : ""}`}>
                  <input
                    type="radio"
                    name="conflict-policy"
                    checked={policy === "skip"}
                    onChange={() => setPolicy("skip")}
                  />
                  <span>
                    <strong>Lewati</strong> file yang bentrok
                  </span>
                </label>
              </div>

              <label className="checkbox-row" style={{ marginTop: 6 }}>
                <input
                  type="checkbox"
                  checked={applyAll}
                  onChange={(e) => setApplyAll(e.target.checked)}
                />
                <span>Terapkan untuk semua konflik pada sesi ini</span>
              </label>
            </fieldset>
          )}

          <div className="modal-footer split">
            <button
              type="button"
              className="btn"
              onClick={() => onRespond(offer.transfer_id, false, policy, {})}
            >
              Tolak
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={insufficient_space || remainingMs === 0}
              onClick={handleAccept}
            >
              Terima
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
