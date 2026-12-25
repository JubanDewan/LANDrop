export type DeviceOs = "windows" | "android" | "macos" | "linux" | "ios" | "unknown";

export type TransferKind = "files" | "folder" | "text";
export type TransferDirection = "send" | "receive";
export type ConflictPolicy = "keep_both" | "overwrite" | "skip";
export type ThemeMode = "system" | "light" | "dark";

export type TransferPhase =
  | "pending_approval"
  | "transferring"
  | "verifying_sha256"
  | "paused_disconnected"
  | "reconnecting"
  | "completed"
  | "failed"
  | "cancelled";

export interface DeviceInfo {
  device_id: string;
  alias: string;
  os: DeviceOs;
  ip: string;
  port: number;
  fingerprint: string;
  room_code: string;
  protocol_version: string;
}

export interface NetworkStatus {
  online: boolean;
  local_ip: string | null;
  network_name: string | null;
  ip_short: string;
}

export interface DiscoveredPeer {
  device_id: string;
  alias: string;
  os: DeviceOs;
  ip: string;
  ip_short: string;
  port: number;
  fingerprint: string;
  room_code: string;
  source: string;
  first_seen_ms: number;
  last_seen_ms: number;
  is_new: boolean;
}

export interface FileItemMeta {
  id: string;
  relative_path: string;
  file_name: string;
  size: number;
  is_dir: boolean;
  compress_on_the_fly: boolean;
}

export interface TransferOffer {
  transfer_id: string;
  sender: DeviceInfo;
  kind: TransferKind;
  root_name: string | null;
  items: FileItemMeta[];
  total_size: number;
  file_count: number;
  folder_count: number;
  text_preview: string | null;
  timeout_secs: number;
}

export interface IncomingOfferEvent {
  offer: TransferOffer;
  verification_code: string;
  available_disk_bytes: number;
  insufficient_space: boolean;
  conflicting_files: string[];
  expires_at_ms: number;
}

export interface FileProgressSnapshot {
  file_id: string;
  relative_path: string;
  size: number;
  bytes_transferred: number;
  sha256_verified: boolean;
  sha256: string | null;
  skipped: boolean;
  saved_path: string | null;
}

export interface TransferProgressEvent {
  transfer_id: string;
  direction: TransferDirection;
  peer_name: string;
  peer_os: DeviceOs;
  peer_ip: string;
  kind: TransferKind;
  title: string;
  phase: TransferPhase;
  bytes_transferred: number;
  total_bytes: number;
  percent: number;
  speed_bytes_per_sec: number;
  eta_seconds: number | null;
  current_file: string | null;
  files: FileProgressSnapshot[];
  verification_code: string | null;
  error_message: string | null;
  resumable: boolean;
  save_dir: string | null;
  on_the_fly_folder: boolean;
  parallel_streams?: number;
}

export interface ReceivedTextEvent {
  id: string;
  sender_name: string;
  sender_os: DeviceOs;
  sender_ip: string;
  text: string;
  urls: string[];
  timestamp_ms: number;
}

export interface HistoryEntry {
  id: string;
  direction: TransferDirection;
  kind: TransferKind;
  title: string;
  total_size: number;
  file_count: number;
  peer_name: string;
  peer_os: DeviceOs;
  peer_ip: string;
  timestamp_ms: number;
  status: TransferPhase;
  sha256_verified: boolean;
  save_path: string | null;
  text_content: string | null;
}

export interface OutgoingPathInput {
  path: string;
  display_name?: string;
  size_hint?: number;
}

export interface SelectedItemSummary {
  id: string;
  path: string;
  name: string;
  size: number;
  is_dir: boolean;
  file_count: number;
}

export interface AppSettings {
  alias: string;
  theme_mode: ThemeMode;
  save_dir: string;
  default_conflict_policy: ConflictPolicy;
  chunk_size_kb: number;
  parallel_streams: number;
  port: number;
}

export interface AppSnapshot {
  self_info: DeviceInfo;
  network: NetworkStatus;
  peers: DiscoveredPeer[];
  history: HistoryEntry[];
  settings: AppSettings;
  active_transfers: TransferProgressEvent[];
  pending_offers: IncomingOfferEvent[];
  qr_svg: string;
  qr_payload: string;
}
