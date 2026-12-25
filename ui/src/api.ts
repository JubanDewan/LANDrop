import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";
import type {
  AppSettings,
  AppSnapshot,
  ConflictPolicy,
  DiscoveredPeer,
  HistoryEntry,
  IncomingOfferEvent,
  ReceivedTextEvent,
  TransferProgressEvent,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

function buildBrowserPreviewSnapshot(): AppSnapshot {
  const savedTheme = (localStorage.getItem("landrop_preview_theme") as
    | "system"
    | "light"
    | "dark"
    | null) ?? "system";
  const savedAlias = localStorage.getItem("landrop_preview_alias") || "Perangkat-Lokal";
  const savedDir = localStorage.getItem("landrop_preview_dir") || "Downloads/LANDrop";
  const savedStreams = Number(localStorage.getItem("landrop_preview_streams") || "4") || 4;
  const payload = JSON.stringify({
    v: 1,
    ip: "127.0.0.1",
    port: 53317,
    fp: "0000000000000000000000000000000000000000000000000000000000000000",
    name: savedAlias,
    os: "windows",
    code: "PRVW01",
  });
  const previewQrSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 29 29" width="180" height="180" shape-rendering="crispEdges"><rect width="29" height="29" fill="#FFFFFF"/><path fill="#18181B" d="M2 2h7v7H2V2zm1 1v5h5V3H3zm1 1h3v3H4V4zm16-2h7v7h-7V2zm1 1v5h5V3h-5zm1 1h3v3h-3V4zM2 20h7v7H2v-7zm1 1v5h5v-5H3zm1 1h3v3H4v-3zm8-18h2v2h-2V4zm3 0h2v4h-2V4zm-3 4h2v3h-2V8zm4 2h3v2h-3v-2zm-7 2h4v2h-4v-2zm6 2h2v3h-2v-3zm3 0h3v2h-3v-2zm-12 2h3v2H5v-2zm5 1h3v3h-3v-3zm5 1h2v3h-2v-3zm4 0h4v2h-4v-2zm-8 4h3v2h-3v-2zm5 0h2v4h-2v-4zm4 1h3v3h-3v-3z"/></svg>`;
  return {
    self_info: {
      device_id: "browser-preview-local",
      alias: savedAlias,
      os: "windows",
      ip: "127.0.0.1",
      port: 53317,
      fingerprint:
        "0000000000000000000000000000000000000000000000000000000000000000",
      room_code: "PRVW01",
      protocol_version: "1.0",
    },
    network: {
      online: false,
      local_ip: null,
      network_name: null,
      ip_short: "Offline",
    },
    peers: [],
    history: [],
    settings: {
      alias: savedAlias,
      theme_mode: savedTheme,
      save_dir: savedDir,
      default_conflict_policy: "keep_both",
      chunk_size_kb: 256,
      parallel_streams: savedStreams,
      port: 53317,
    },
    active_transfers: [],
    pending_offers: [],
    qr_svg: previewQrSvg,
    qr_payload: payload,
  };
}

export async function getAppSnapshot(): Promise<AppSnapshot> {
  if (!isTauriRuntime()) {
    return buildBrowserPreviewSnapshot();
  }
  return invoke<AppSnapshot>("get_app_snapshot");
}

export async function refreshNetworkAndPeers(): Promise<AppSnapshot> {
  if (!isTauriRuntime()) {
    return buildBrowserPreviewSnapshot();
  }
  return invoke<AppSnapshot>("refresh_network_and_peers");
}

export async function updateSettings(settings: AppSettings): Promise<AppSnapshot> {
  if (!isTauriRuntime()) {
    localStorage.setItem("landrop_preview_theme", settings.theme_mode);
    localStorage.setItem("landrop_preview_alias", settings.alias);
    localStorage.setItem("landrop_preview_dir", settings.save_dir);
    localStorage.setItem("landrop_preview_streams", String(settings.parallel_streams));
    return {
      ...buildBrowserPreviewSnapshot(),
      settings,
    };
  }
  return invoke<AppSnapshot>("update_settings", { settings });
}

export async function connectManualPeer(input: string): Promise<DiscoveredPeer> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Koneksi langsung memerlukan runtime native Tauri. Jalankan melalui aplikasi desktop atau Android LANDrop."
    );
  }
  return invoke<DiscoveredPeer>("connect_manual_peer", { input });
}

export async function sendFilesToPeer(
  peerId: string,
  paths: string[]
): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Pengiriman file hanya aktif saat aplikasi dijalankan di Tauri.");
  }
  return invoke<string>("send_files_to_peer", { peerId, paths });
}

export async function resumeTransfer(transferId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("resume_transfer", { transferId });
}

export async function cancelTransfer(transferId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("cancel_transfer", { transferId });
}

export async function dismissTransfer(transferId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("dismiss_transfer", { transferId });
}

export async function respondToOffer(
  transferId: string,
  accepted: boolean,
  conflictPolicy: ConflictPolicy,
  perFilePolicy: Record<string, ConflictPolicy> = {}
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("respond_to_offer", {
    transferId,
    accepted,
    conflictPolicy,
    perFilePolicy,
  });
}

export async function sendTextToPeer(peerId: string, text: string): Promise<void> {
  if (!isTauriRuntime()) {
    throw new Error("Kirim teks memerlukan runtime native Tauri.");
  }
  await invoke("send_text_to_peer", { peerId, text });
}

export async function clearHistory(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("clear_history");
}

export async function openInFileManager(path: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("open_in_file_manager", { path });
}

export async function pickFilesDialog(): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  const selected = await openDialog({ multiple: true, directory: false });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export async function pickFolderDialog(): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  const selected = await openDialog({ multiple: false, directory: true });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export async function pickSaveDirectoryDialog(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({ multiple: false, directory: true });
  if (!selected || Array.isArray(selected)) return null;
  return selected;
}

export async function readClipboardText(): Promise<string> {
  if (isTauriRuntime()) {
    try {
      const txt = await readText();
      if (txt) return txt;
    } catch {
      // Fall back to navigator.clipboard
    }
  }
  if (navigator.clipboard?.readText) {
    return navigator.clipboard.readText();
  }
  throw new Error("Akses clipboard tidak diizinkan oleh sistem.");
}

export async function copyToClipboard(text: string): Promise<void> {
  if (isTauriRuntime()) {
    try {
      await writeText(text);
      return;
    } catch {
      // Fall back to navigator.clipboard
    }
  }
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text);
    return;
  }
  throw new Error("Tidak dapat menyalin ke clipboard.");
}

export async function openExternalUrl(url: string): Promise<void> {
  if (isTauriRuntime()) {
    await openUrl(url);
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

export interface EventHandlers {
  onPeersUpdated: (peers: DiscoveredPeer[]) => void;
  onIncomingOffer: (offer: IncomingOfferEvent) => void;
  onOfferResolved: (transferId: string) => void;
  onTransferProgress: (evt: TransferProgressEvent) => void;
  onTextReceived: (evt: ReceivedTextEvent) => void;
  onHistoryUpdated: (entries: HistoryEntry[]) => void;
  onSnapshotUpdated: (snapshot: AppSnapshot) => void;
}

export async function subscribeEvents(handlers: EventHandlers): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  const unlisteners: UnlistenFn[] = [];
  unlisteners.push(
    await listen<DiscoveredPeer[]>("peers-updated", (e) =>
      handlers.onPeersUpdated(e.payload)
    )
  );
  unlisteners.push(
    await listen<IncomingOfferEvent>("incoming-offer", (e) =>
      handlers.onIncomingOffer(e.payload)
    )
  );
  unlisteners.push(
    await listen<string>("offer-resolved", (e) =>
      handlers.onOfferResolved(e.payload)
    )
  );
  unlisteners.push(
    await listen<TransferProgressEvent>("transfer-progress", (e) =>
      handlers.onTransferProgress(e.payload)
    )
  );
  unlisteners.push(
    await listen<ReceivedTextEvent>("text-received", (e) =>
      handlers.onTextReceived(e.payload)
    )
  );
  unlisteners.push(
    await listen<HistoryEntry[]>("history-updated", (e) =>
      handlers.onHistoryUpdated(e.payload)
    )
  );
  unlisteners.push(
    await listen<AppSnapshot>("snapshot-updated", (e) =>
      handlers.onSnapshotUpdated(e.payload)
    )
  );
  return () => {
    for (const u of unlisteners) {
      u();
    }
  };
}
