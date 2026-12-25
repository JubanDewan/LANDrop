import { useEffect, useState } from "react";
import type { DeviceInfo } from "../types";
import { copyToClipboard } from "../api";
import { CloseIcon, CopyIcon } from "./Icons";

interface FallbackModalProps {
  open: boolean;
  initialTab?: "receive" | "send";
  selfInfo: DeviceInfo;
  qrSvg: string;
  qrPayload: string;
  onClose: () => void;
  onConnectManual: (input: string) => Promise<void>;
}

export function FallbackModal({
  open,
  initialTab = "receive",
  selfInfo,
  qrSvg,
  qrPayload,
  onClose,
  onConnectManual,
}: FallbackModalProps) {
  const [tab, setTab] = useState<"receive" | "send">(initialTab);
  const [input, setInput] = useState("");
  const [connecting, setConnecting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copiedField, setCopiedField] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setTab(initialTab);
      setError(null);
    }
  }, [open, initialTab]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const addressText = `${selfInfo.ip}:${selfInfo.port}`;

  const handleCopy = async (label: string, value: string) => {
    try {
      await copyToClipboard(value);
      setCopiedField(label);
      setTimeout(() => setCopiedField(null), 1800);
    } catch {
      setError("Gagal menyalin ke clipboard.");
    }
  };

  const handleConnect = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!input.trim()) {
      setError("Masukkan alamat IP:Port, Kode Ruang 6 karakter, atau payload QR.");
      return;
    }
    setConnecting(true);
    try {
      await onConnectManual(input.trim());
      setInput("");
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setConnecting(false);
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="fallback-modal-title"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-panel">
        <div className="modal-content">
          <div className="modal-header">
            <div>
              <h2 id="fallback-modal-title" className="modal-title">
                Hubungkan Langsung (Bypass AP Isolation)
              </h2>
              <p className="section-subtitle">
                Gunakan QR, alamat IP:Port, atau Kode Ruang saat broadcast Wi-Fi diblokir.
              </p>
            </div>
            <button
              type="button"
              className="btn btn-icon btn-ghost"
              onClick={onClose}
              aria-label="Tutup dialog koneksi langsung"
            >
              <CloseIcon />
            </button>
          </div>

          <div className="tab-bar" role="tablist" aria-label="Mode koneksi langsung">
            <button
              type="button"
              role="tab"
              aria-selected={tab === "receive"}
              className="tab-btn"
              onClick={() => {
                setTab("receive");
                setError(null);
              }}
            >
              Terima (Tampilkan QR)
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab === "send"}
              className="tab-btn"
              onClick={() => {
                setTab("send");
                setError(null);
              }}
            >
              Kirim (Input IP / Kode)
            </button>
          </div>

          {tab === "receive" ? (
            <div>
              <div
                className="qr-frame"
                aria-label="QR Code alamat koneksi LANDrop"
                dangerouslySetInnerHTML={{ __html: qrSvg }}
              />

              <div className="card-subtle" style={{ marginBottom: 10 }}>
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 8,
                  }}
                >
                  <div>
                    <div className="field-hint">Kode Ruang (6 karakter)</div>
                    <div className="sas-code">{selfInfo.room_code}</div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-compact"
                    onClick={() => handleCopy("room", selfInfo.room_code)}
                  >
                    <CopyIcon />
                    {copiedField === "room" ? "Tersalin" : "Salin Kode"}
                  </button>
                </div>
              </div>

              <div className="card-subtle">
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 8,
                    flexWrap: "wrap",
                  }}
                >
                  <div>
                    <div className="field-hint">Alamat IP:Port Lokal</div>
                    <div className="mono-tabular" style={{ fontWeight: 600 }}>
                      {addressText}
                    </div>
                  </div>
                  <div style={{ display: "flex", gap: 8 }}>
                    <button
                      type="button"
                      className="btn btn-compact"
                      onClick={() => handleCopy("ip", addressText)}
                    >
                      <CopyIcon />
                      {copiedField === "ip" ? "Tersalin" : "Salin IP"}
                    </button>
                    <button
                      type="button"
                      className="btn btn-compact"
                      onClick={() => handleCopy("qr", qrPayload)}
                    >
                      {copiedField === "qr" ? "Tersalin" : "Salin Data QR"}
                    </button>
                  </div>
                </div>
              </div>
            </div>
          ) : (
            <form onSubmit={handleConnect}>
              <div className="field">
                <label htmlFor="manual-target-input">
                  Alamat IP:Port, Kode Ruang, atau hasil pindai QR
                </label>
                <input
                  id="manual-target-input"
                  className="input mono-tabular"
                  type="text"
                  value={input}
                  onChange={(e) => setInput(e.target.value)}
                  placeholder="Contoh: 192.168.1.18:53317 atau AB3K9M"
                  autoFocus
                />
                <span className="field-hint">
                  Mendukung IP:Port, Kode Ruang 6 karakter pada subnet yang sama, tautan
                  landrop://, dan teks JSON QR.
                </span>
              </div>

              {error && (
                <div className="banner danger" role="alert" style={{ marginBottom: 12 }}>
                  <span>{error}</span>
                </div>
              )}

              <div className="modal-footer">
                <button type="button" className="btn" onClick={onClose}>
                  Batal
                </button>
                <button type="submit" className="btn btn-primary" disabled={connecting}>
                  {connecting ? "Menghubungkan..." : "Hubungkan Perangkat"}
                </button>
              </div>
            </form>
          )}
        </div>
      </div>
    </div>
  );
}
