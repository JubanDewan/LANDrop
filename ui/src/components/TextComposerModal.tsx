import { useEffect, useState } from "react";
import type { DiscoveredPeer, ReceivedTextEvent } from "../types";
import { copyToClipboard, openExternalUrl, readClipboardText } from "../api";
import { formatOsLabel, formatTimeShort } from "../format";
import { CloseIcon, CopyIcon, TextClipboardIcon } from "./Icons";

interface TextComposerModalProps {
  peer: DiscoveredPeer | null;
  onClose: () => void;
  onSubmit: (peer: DiscoveredPeer, text: string) => Promise<void>;
}

export function TextComposerModal({ peer, onClose, onSubmit }: TextComposerModalProps) {
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!peer) return;
    setError(null);
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [peer, onClose]);

  if (!peer) return null;

  const handlePasteClipboard = async () => {
    setError(null);
    try {
      const clip = await readClipboardText();
      if (!clip) {
        setError("Clipboard sedang kosong.");
        return;
      }
      setText(clip);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Gagal membaca clipboard.");
    }
  };

  const handleSend = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!text.trim()) {
      setError("Isi teks terlebih dahulu atau tempel dari clipboard.");
      return;
    }
    setSending(true);
    setError(null);
    try {
      await onSubmit(peer, text);
      setText("");
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSending(false);
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="text-composer-title"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-panel">
        <div className="modal-content">
          <div className="modal-header">
            <div>
              <h2 id="text-composer-title" className="modal-title">
                Kirim Teks ke {peer.alias}
              </h2>
              <p className="section-subtitle">
                {formatOsLabel(peer.os)} · <span className="mono-tabular">{peer.ip_short}</span>
              </p>
            </div>
            <button
              type="button"
              className="btn btn-icon btn-ghost"
              onClick={onClose}
              aria-label="Tutup dialog kirim teks"
            >
              <CloseIcon />
            </button>
          </div>

          <form onSubmit={handleSend}>
            <div className="field">
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 8,
                }}
              >
                <label htmlFor="text-payload-input">Pesan atau tautan</label>
                <button
                  type="button"
                  className="btn btn-compact"
                  onClick={handlePasteClipboard}
                >
                  <TextClipboardIcon size={14} />
                  Tempel dari Clipboard
                </button>
              </div>
              <textarea
                id="text-payload-input"
                className="textarea"
                value={text}
                onChange={(e) => setText(e.target.value)}
                placeholder="Ketik catatan, token, atau tempel tautan..."
                autoFocus
              />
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
              <button type="submit" className="btn btn-primary" disabled={sending}>
                {sending ? "Mengirim..." : "Kirim Teks"}
              </button>
            </div>
          </form>
        </div>
      </div>
    </div>
  );
}

interface ReceivedTextCardProps {
  item: ReceivedTextEvent;
  onDismiss: (id: string) => void;
}

export function ReceivedTextCard({ item, onDismiss }: ReceivedTextCardProps) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await copyToClipboard(item.text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Ignore copy failure
    }
  };

  const firstUrl = item.urls[0];

  return (
    <article className="received-text-card" aria-label={`Teks diterima dari ${item.sender_name}`}>
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 8,
        }}
      >
        <div style={{ fontSize: "0.86rem" }}>
          <strong>Teks dari {item.sender_name}</strong>{" "}
          <span style={{ color: "var(--text-muted)" }}>
            ({formatOsLabel(item.sender_os)} ·{" "}
            <span className="mono-tabular">{formatTimeShort(item.timestamp_ms)}</span>)
          </span>
        </div>
        <button
          type="button"
          className="btn btn-icon btn-ghost"
          onClick={() => onDismiss(item.id)}
          aria-label="Tutup kartu teks masuk"
        >
          <CloseIcon size={15} />
        </button>
      </div>

      <div className="received-text-body">{item.text}</div>

      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
        <button type="button" className="btn btn-primary btn-compact" onClick={handleCopy}>
          <CopyIcon />
          {copied ? "Tersalin" : "Salin"}
        </button>
        {firstUrl && (
          <button
            type="button"
            className="btn btn-compact"
            onClick={() => void openExternalUrl(firstUrl)}
          >
            Buka Tautan
          </button>
        )}
      </div>
    </article>
  );
}
