import { useState } from "react";
import type {
  AppSettings,
  DeviceInfo,
  NetworkStatus,
  ReceivedTextEvent,
} from "../types";
import {
  copyToClipboard,
  getAndroidPublicDownloadDir,
  isAndroidNative,
  openInFileManager,
  requestAndroidStoragePermission,
} from "../api";
import { formatOsLabel } from "../format";
import {
  CopyIcon,
  FolderIcon,
  OsIcon,
  RefreshIcon,
  SettingsIcon,
  ShieldCheckIcon,
} from "./Icons";
import { ReceivedTextCard } from "./TextComposerModal";

interface ReceiveViewProps {
  selfInfo: DeviceInfo;
  network: NetworkStatus;
  settings: AppSettings;
  qrSvg: string;
  qrPayload: string;
  receivedTexts: ReceivedTextEvent[];
  androidDirectAccess: boolean;
  loading: boolean;
  onRefresh: () => void;
  onDismissText: (id: string) => void;
  onOpenSettings: () => void;
}

function conflictPolicyLabel(policy: AppSettings["default_conflict_policy"]): string {
  switch (policy) {
    case "overwrite":
      return "Timpa file lama";
    case "skip":
      return "Lewati file bentrok";
    default:
      return "Simpan Keduanya (beri nomor)";
  }
}

export function ReceiveView({
  selfInfo,
  network,
  settings,
  qrSvg,
  qrPayload,
  receivedTexts,
  androidDirectAccess,
  loading,
  onRefresh,
  onDismissText,
  onOpenSettings,
}: ReceiveViewProps) {
  const [copiedField, setCopiedField] = useState<string | null>(null);
  const [folderError, setFolderError] = useState<string | null>(null);
  const isAndroid = isAndroidNative();
  const displaySaveDir = isAndroid ? getAndroidPublicDownloadDir() : settings.save_dir;
  const addressText = `${selfInfo.ip}:${selfInfo.port}`;

  const handleCopy = async (label: string, value: string) => {
    try {
      await copyToClipboard(value);
      setCopiedField(label);
      setTimeout(() => setCopiedField(null), 1800);
    } catch {
      setCopiedField(null);
    }
  };

  const handleOpenFolder = async () => {
    setFolderError(null);
    try {
      await openInFileManager(displaySaveDir);
    } catch (err) {
      setFolderError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <section aria-labelledby="receive-heading">
      <div className="section-header">
        <div>
          <h2 id="receive-heading" className="section-title">
            Mode Penerima
          </h2>
          <p className="section-subtitle">
            Perangkat ini aktif mendengarkan transfer TLS masuk dan otomatis menyimpan ke folder
            tujuan.
          </p>
        </div>

        <button
          type="button"
          className="btn btn-compact"
          onClick={onRefresh}
          disabled={loading}
          aria-label="Perbarui status jaringan penerima"
        >
          <RefreshIcon size={15} />
          {loading ? "Memeriksa..." : "Segarkan"}
        </button>
      </div>

      {!network.online && (
        <div className="banner warning" role="status" style={{ marginBottom: 14 }}>
          <span>
            Wi-Fi lokal belum terhubung. Sambungkan ke jaringan Wi-Fi yang sama dengan pengirim
            agar perangkat ini dapat ditemukan.
          </span>
        </div>
      )}

      {isAndroid && !androidDirectAccess && (
        <div className="banner warning" role="status" style={{ marginBottom: 14 }}>
          <div style={{ flex: 1 }}>
            <div style={{ fontWeight: 600, marginBottom: 4 }}>
              Folder bawaan aktif: Downloads/LAN-Drop
            </div>
            <div style={{ fontSize: "0.85rem", marginBottom: 10 }}>
              File masuk tetap disimpan otomatis ke{" "}
              <span className="mono-tabular">Downloads/LAN-Drop</span>. Aktifkan akses penyimpanan
              langsung agar file berukuran multi-GB tidak perlu disalin ulang.
            </div>
            <button
              type="button"
              className="btn btn-warning btn-compact"
              onClick={() => requestAndroidStoragePermission()}
            >
              Aktifkan Akses Langsung Downloads/LAN-Drop
            </button>
          </div>
        </div>
      )}

      {folderError && (
        <div className="banner danger" role="alert" style={{ marginBottom: 14 }}>
          <span>{folderError}</span>
        </div>
      )}

      <div className="receive-grid">
        <div style={{ display: "flex", flexDirection: "column", gap: 14, minWidth: 0 }}>
          <div className="card">
            <div className="receive-identity-row">
              <div className="peer-identity">
                <div className="peer-os-box">
                  <OsIcon os={selfInfo.os} size={18} />
                </div>
                <div style={{ minWidth: 0 }}>
                  <div className="peer-name">{selfInfo.alias}</div>
                  <div className="peer-meta">
                    <span
                      className={`status-dot ${network.online ? "online" : "offline"}`}
                      aria-hidden="true"
                    />
                    <span>{formatOsLabel(selfInfo.os)}</span>
                    <span className="peer-ip-tag">{addressText}</span>
                  </div>
                </div>
              </div>
              <span className="badge-inline verified">
                <ShieldCheckIcon size={12} />
                TLS 1.3 Siap
              </span>
            </div>

            <div className="card-subtle" style={{ marginTop: 12 }}>
              <div className="field-hint">Folder Penyimpanan Otomatis</div>
              <div
                className="mono-tabular"
                style={{
                  fontSize: "0.86rem",
                  fontWeight: 600,
                  marginTop: 4,
                  wordBreak: "break-all",
                }}
              >
                {displaySaveDir}
              </div>
              <div className="field-hint" style={{ marginTop: 6 }}>
                Aturan bentrok: {conflictPolicyLabel(settings.default_conflict_policy)} · Cek
                integritas SHA-256 otomatis.
              </div>
              <div style={{ display: "flex", gap: 8, marginTop: 10, flexWrap: "wrap" }}>
                <button
                  type="button"
                  className="btn btn-compact"
                  onClick={() => void handleOpenFolder()}
                >
                  <FolderIcon size={15} />
                  Buka Folder
                </button>
                <button
                  type="button"
                  className="btn btn-compact btn-ghost"
                  onClick={onOpenSettings}
                >
                  <SettingsIcon size={15} />
                  Ubah Pengaturan
                </button>
              </div>
            </div>

            <p style={{ margin: "12px 0 0", fontSize: "0.86rem", color: "var(--text-muted)" }}>
              Saat pengirim mulai mengirim file atau folder, dialog persetujuan berisi kode
              verifikasi 6 digit dan ringkasan ukuran akan muncul otomatis di layar.
            </p>
          </div>

          <div className="card">
            <h3 className="section-title" style={{ fontSize: "0.95rem", marginBottom: 10 }}>
              Teks & Clipboard Masuk
            </h3>
            {receivedTexts.length === 0 ? (
              <p style={{ margin: 0, fontSize: "0.88rem", color: "var(--text-muted)" }}>
                Belum ada teks yang diterima pada sesi ini. Pesan teks atau tautan yang dikirim ke
                perangkat ini langsung muncul di sini dengan tombol Salin 1-ketuk.
              </p>
            ) : (
              <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                {receivedTexts.map((txt) => (
                  <ReceivedTextCard
                    key={txt.id}
                    item={txt}
                    onDismiss={onDismissText}
                  />
                ))}
              </div>
            )}
          </div>
        </div>

        <aside aria-label="QR Code dan Kode Ruang penerima">
          <div className="card">
            <h3 className="section-title" style={{ fontSize: "0.95rem", marginBottom: 4 }}>
              QR & Kode Ruang (Bypass AP Isolation)
            </h3>
            <p className="section-subtitle" style={{ marginBottom: 14 }}>
              Bagikan kode ini ke pengirim jika jaringan Wi-Fi memblokir deteksi otomatis.
            </p>

            <div
              className="qr-frame"
              aria-label="QR Code alamat koneksi perangkat penerima"
              dangerouslySetInnerHTML={{ __html: qrSvg }}
            />

            <div className="card-subtle" style={{ marginBottom: 10 }}>
              <div className="copy-row">
                <div>
                  <div className="field-hint">Kode Ruang</div>
                  <div className="sas-code">{selfInfo.room_code}</div>
                </div>
                <button
                  type="button"
                  className="btn btn-compact"
                  onClick={() => void handleCopy("room", selfInfo.room_code)}
                >
                  <CopyIcon />
                  {copiedField === "room" ? "Tersalin" : "Salin Kode"}
                </button>
              </div>
            </div>

            <div className="card-subtle">
              <div className="copy-row">
                <div style={{ minWidth: 0 }}>
                  <div className="field-hint">Alamat IP:Port Lokal</div>
                  <div className="mono-tabular" style={{ fontWeight: 600, wordBreak: "break-all" }}>
                    {addressText}
                  </div>
                </div>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <button
                    type="button"
                    className="btn btn-compact"
                    onClick={() => void handleCopy("ip", addressText)}
                  >
                    <CopyIcon />
                    {copiedField === "ip" ? "Tersalin" : "Salin IP"}
                  </button>
                  <button
                    type="button"
                    className="btn btn-compact"
                    onClick={() => void handleCopy("qr", qrPayload)}
                  >
                    {copiedField === "qr" ? "Tersalin" : "Data QR"}
                  </button>
                </div>
              </div>
            </div>
          </div>
        </aside>
      </div>
    </section>
  );
}
