import type { DeviceInfo, NetworkStatus } from "../types";

export type AppView = "send" | "history" | "settings";

interface HeaderBarProps {
  selfInfo: DeviceInfo;
  network: NetworkStatus;
  activeView: AppView;
  onSelectView: (view: AppView) => void;
  historyCount: number;
}

export function HeaderBar({
  selfInfo,
  network,
  activeView,
  onSelectView,
  historyCount,
}: HeaderBarProps) {
  const statusLabel = network.online
    ? `Terlihat di Wi-Fi ${network.network_name ? `"${network.network_name}"` : "Lokal"}`
    : "Offline · Hubungkan ke Wi-Fi";

  return (
    <>
      <header className="app-header">
        <div className="header-inner">
          <div className="brand-group">
            <h1 className="brand-mark">
              <span className="brand-square" aria-hidden="true">
                LD
              </span>
              LANDrop
            </h1>

            <div className="identity-pill" role="status" aria-live="polite">
              <span
                className={`status-dot ${network.online ? "online" : "offline"}`}
                aria-hidden="true"
              />
              <span className="identity-pill-text">
                <strong>{selfInfo.alias}</strong> · {statusLabel}
              </span>
              {network.online && (
                <span className="mono-tabular" style={{ color: "var(--text-muted)" }}>
                  {network.ip_short}
                </span>
              )}
            </div>
          </div>

          <nav className="desktop-nav" aria-label="Navigasi utama" role="tablist">
            <button
              type="button"
              role="tab"
              aria-selected={activeView === "send"}
              className="nav-tab"
              onClick={() => onSelectView("send")}
            >
              Perangkat
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeView === "history"}
              className="nav-tab"
              onClick={() => onSelectView("history")}
            >
              Riwayat
              {historyCount > 0 && (
                <span className="badge-inline mono-tabular">{historyCount}</span>
              )}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeView === "settings"}
              className="nav-tab"
              onClick={() => onSelectView("settings")}
            >
              Pengaturan
            </button>
          </nav>
        </div>
      </header>

      <nav className="mobile-nav" aria-label="Navigasi bawah" role="tablist">
        <button
          type="button"
          role="tab"
          aria-selected={activeView === "send"}
          className="mobile-nav-btn"
          onClick={() => onSelectView("send")}
        >
          <span>Perangkat</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeView === "history"}
          className="mobile-nav-btn"
          onClick={() => onSelectView("history")}
        >
          <span>Riwayat{historyCount > 0 ? ` (${historyCount})` : ""}</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeView === "settings"}
          className="mobile-nav-btn"
          onClick={() => onSelectView("settings")}
        >
          <span>Pengaturan</span>
        </button>
      </nav>
    </>
  );
}
