import { useEffect, useState } from "react";
import type { AppSettings, ConflictPolicy, DeviceInfo, ThemeMode } from "../types";
import {
  getAndroidPublicDownloadDir,
  isAndroidNative,
  isTauriRuntime,
  pickSaveDirectoryDialog,
  requestAndroidStoragePermission,
} from "../api";
import { FolderIcon, ShieldCheckIcon, ThemeIcon } from "./Icons";

const PARALLEL_STREAM_OPTIONS = [1, 2, 4, 6, 8, 10, 12, 16] as const;

function streamHintText(streams: number): string {
  if (streams <= 1) {
    return "1 jalur (berurutan): paling ringan untuk perangkat lama atau Wi-Fi sangat lemah.";
  }
  if (streams <= 4) {
    return `${streams} jalur paralel: seimbang untuk Wi-Fi standar (file >= 16 MB dipecah per segmen, file kecil dikirim bersamaan).`;
  }
  if (streams <= 10) {
    return `${streams} jalur paralel: throughput tinggi pada Wi-Fi 5/6 atau jaringan dengan packet loss ringan.`;
  }
  return `${streams} jalur paralel: kapasitas penuh untuk LAN Gigabit atau Wi-Fi 6E dengan ratusan file atau file puluhan GB.`;
}

interface SettingsViewProps {
  settings: AppSettings;
  selfInfo: DeviceInfo;
  androidDirectAccess: boolean;
  onSaveSettings: (next: AppSettings) => Promise<void>;
  onChangeTheme: (mode: ThemeMode) => Promise<void>;
}

export function SettingsView({
  settings,
  selfInfo,
  androidDirectAccess,
  onSaveSettings,
  onChangeTheme,
}: SettingsViewProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [saving, setSaving] = useState(false);
  const [feedback, setFeedback] = useState<{ kind: "ok" | "err"; text: string } | null>(null);
  const isAndroid = isAndroidNative();
  const androidPublicDir = getAndroidPublicDownloadDir();

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  const handlePickFolder = async () => {
    const picked = await pickSaveDirectoryDialog();
    if (picked) {
      setDraft((prev) => ({ ...prev, save_dir: picked }));
    }
  };

  const handleThemePick = async (mode: ThemeMode) => {
    setDraft((prev) => ({ ...prev, theme_mode: mode }));
    setFeedback(null);
    try {
      await onChangeTheme(mode);
    } catch (err) {
      setFeedback({
        kind: "err",
        text: err instanceof Error ? err.message : String(err),
      });
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setFeedback(null);
    try {
      await onSaveSettings(draft);
      setFeedback({ kind: "ok", text: "Pengaturan tersimpan dan langsung diterapkan." });
    } catch (err) {
      setFeedback({
        kind: "err",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <section aria-labelledby="settings-heading" style={{ maxWidth: 680 }}>
      <div className="section-header">
        <div>
          <h2 id="settings-heading" className="section-title">
            Pengaturan Perangkat & Transfer
          </h2>
          <p className="section-subtitle">
            Konfigurasi identitas lokal, tema tampilan, folder simpan, dan ukuran chunk streaming.
          </p>
        </div>
      </div>

      <form className="card" onSubmit={handleSubmit}>
        <div className="field">
          <span id="setting-theme-label" className="field-label">
            Tema Tampilan
          </span>
          <div
            className="theme-segmented"
            role="radiogroup"
            aria-labelledby="setting-theme-label"
          >
            <button
              type="button"
              role="radio"
              aria-checked={draft.theme_mode === "system"}
              className={`theme-option ${draft.theme_mode === "system" ? "active" : ""}`}
              onClick={() => void handleThemePick("system")}
            >
              Sistem
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={draft.theme_mode === "light"}
              className={`theme-option ${draft.theme_mode === "light" ? "active" : ""}`}
              onClick={() => void handleThemePick("light")}
            >
              <ThemeIcon dark={true} size={15} />
              Terang
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={draft.theme_mode === "dark"}
              className={`theme-option ${draft.theme_mode === "dark" ? "active" : ""}`}
              onClick={() => void handleThemePick("dark")}
            >
              <ThemeIcon dark={false} size={15} />
              Gelap
            </button>
          </div>
          <span className="field-hint">
            Mode Terang memakai palet Classic Paper; Mode Gelap memakai Deep Obsidian ramah OLED.
          </span>
        </div>

        <div className="field">
          <label htmlFor="setting-alias">Nama Perangkat di Wi-Fi</label>
          <input
            id="setting-alias"
            className="input"
            type="text"
            value={draft.alias}
            onChange={(e) => setDraft({ ...draft, alias: e.target.value })}
            placeholder="Contoh: Laptop-Kerja"
          />
          <span className="field-hint">
            Nama ini terlihat oleh pengguna LANDrop lain pada jaringan lokal yang sama.
          </span>
        </div>

        <div className="field">
          <label htmlFor="setting-save-dir">Folder Penyimpanan File Masuk</label>
          {isAndroid ? (
            <>
              <input
                id="setting-save-dir"
                className="input mono-tabular"
                type="text"
                value={androidPublicDir}
                readOnly
              />
              <span className="field-hint">
                File hasil terima di Android otomatis disimpan ke folder{" "}
                <strong className="mono-tabular">Downloads/LAN-Drop</strong>.
              </span>
              <div style={{ marginTop: 6, display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                {androidDirectAccess ? (
                  <span className="badge-inline verified">
                    <ShieldCheckIcon size={13} />
                    Akses penyimpanan langsung aktif
                  </span>
                ) : (
                  <button
                    type="button"
                    className="btn btn-compact"
                    onClick={() => requestAndroidStoragePermission()}
                  >
                    <FolderIcon size={15} />
                    Aktifkan Akses Langsung (File Besar)
                  </button>
                )}
              </div>
            </>
          ) : (
            <div style={{ display: "flex", gap: 8 }}>
              <input
                id="setting-save-dir"
                className="input mono-tabular"
                type="text"
                value={draft.save_dir}
                onChange={(e) => setDraft({ ...draft, save_dir: e.target.value })}
              />
              {isTauriRuntime() && (
                <button type="button" className="btn" onClick={() => void handlePickFolder()}>
                  <FolderIcon size={15} />
                  Pilih
                </button>
              )}
            </div>
          )}
        </div>

        <div className="field">
          <label htmlFor="setting-conflict">Aturan Default Bentrok Nama File</label>
          <select
            id="setting-conflict"
            className="select"
            value={draft.default_conflict_policy}
            onChange={(e) =>
              setDraft({
                ...draft,
                default_conflict_policy: e.target.value as ConflictPolicy,
              })
            }
          >
            <option value="keep_both">Simpan Keduanya (otomatis beri nomor, default aman)</option>
            <option value="overwrite">Timpa file lama</option>
            <option value="skip">Lewati file bentrok</option>
          </select>
        </div>

        <div className="field">
          <label htmlFor="setting-chunk">Ukuran Chunk Streaming</label>
          <select
            id="setting-chunk"
            className="select mono-tabular"
            value={draft.chunk_size_kb}
            onChange={(e) =>
              setDraft({ ...draft, chunk_size_kb: Number(e.target.value) })
            }
          >
            <option value={64}>64 KB (Wi-Fi kurang stabil)</option>
            <option value={256}>256 KB (Seimbang, default)</option>
            <option value={512}>512 KB (Wi-Fi 5/6 cepat)</option>
            <option value={1024}>1 MB (File puluhan GB di LAN/Wi-Fi 6E)</option>
          </select>
        </div>

        <div className="field">
          <span id="setting-streams-label" className="field-label">
            Jumlah Jalur Paralel (Multi-Stream)
          </span>
          <div
            className="stream-grid"
            role="radiogroup"
            aria-labelledby="setting-streams-label"
          >
            {PARALLEL_STREAM_OPTIONS.map((count) => {
              const selected = draft.parallel_streams === count;
              return (
                <button
                  key={count}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  className={`stream-option mono-tabular ${selected ? "active" : ""}`}
                  onClick={() => setDraft({ ...draft, parallel_streams: count })}
                >
                  {count}x
                </button>
              );
            })}
          </div>
          <span className="field-hint">{streamHintText(draft.parallel_streams)}</span>
        </div>

        {feedback && (
          <div
            className={`banner ${feedback.kind === "ok" ? "info" : "danger"}`}
            role="status"
            style={{ marginBottom: 14 }}
          >
            <span>{feedback.text}</span>
          </div>
        )}

        <div style={{ display: "flex", justifyContent: "flex-end" }}>
          <button type="submit" className="btn btn-primary" disabled={saving}>
            {saving ? "Menyimpan..." : "Simpan Pengaturan"}
          </button>
        </div>
      </form>

      <div className="card-subtle" style={{ marginTop: 16 }}>
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: 8,
            fontWeight: 600,
            marginBottom: 8,
          }}
        >
          <ShieldCheckIcon size={16} />
          <span>Identitas Sesi TLS Ephemeral</span>
        </div>
        <div style={{ fontSize: "0.84rem", color: "var(--text-muted)", display: "grid", gap: 6 }}>
          <div>
            Alamat Lokal:{" "}
            <span className="mono-tabular" style={{ color: "var(--text)" }}>
              {selfInfo.ip}:{selfInfo.port}
            </span>{" "}
            · Kode Ruang:{" "}
            <span className="mono-tabular" style={{ color: "var(--text)" }}>
              {selfInfo.room_code}
            </span>
          </div>
          <div style={{ wordBreak: "break-all" }}>
            Fingerprint SHA-256:{" "}
            <span className="mono-tabular" style={{ color: "var(--text)" }}>
              {selfInfo.fingerprint}
            </span>
          </div>
        </div>
      </div>
    </section>
  );
}
