import type {
  AppSnapshot,
  IncomingOfferEvent,
  ReceivedTextEvent,
  SelectedItemSummary,
  TransferProgressEvent,
} from "./types";

export interface DemoSceneState {
  snapshot: AppSnapshot;
  receivedTexts: ReceivedTextEvent[];
  stagedItems: SelectedItemSummary[];
  activeView: "send" | "receive" | "history" | "settings";
  fallbackOpen: boolean;
  expandTray: boolean;
  expandOfferFiles: boolean;
}

const DEMO_QR_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 33 33" width="180" height="180" shape-rendering="crispEdges">
<rect width="33" height="33" fill="#FFFFFF"/>
<path fill="#18181B" d="M2 2h7v7H2V2zm1 1v5h5V3H3zm1 1h3v3H4V4zm20-2h7v7h-7V2zm1 1v5h5V3h-5zm1 1h3v3h-3V4zM2 24h7v7H2v-7zm1 1v5h5v-5H3zm1 1h3v3H4v-3zm8-22h2v2h-2V4zm4 0h3v2h-3V4zm-2 3h2v3h-2V7zm4 1h2v2h-2V8zm-8 3h4v2h-4v-2zm6 0h3v2h-3v-2zm5 0h2v4h-2v-4zm-15 2h3v2H6v-2zm4 1h2v3h-2v-3zm4 0h3v2h-3v-2zm5 1h3v2h-3v-2zm4 0h3v2h-3v-2zM2 16h3v2H2v-2zm5 0h2v3H7v-3zm4 1h4v2h-4v-2zm6 0h2v4h-2v-4zm4 1h3v2h-3v-2zm5 0h5v2h-5v-2zM3 20h4v2H3v-2zm7 0h3v2h-3v-2zm5 1h3v3h-3v-3zm5 0h2v2h-2v-2zm4 0h4v2h-4v-2zm-12 4h3v2h-3v-2zm5 0h3v4h-3v-4zm5 1h2v3h-2v-3zm4 0h3v2h-3v-2zm-14 3h4v2h-4v-2zm10 0h5v2h-5v-2z"/>
</svg>`;

export function buildDemoScene(sceneName: string): DemoSceneState {
  const now = Date.now();
  const hour = 60 * 60 * 1000;
  const day = 24 * hour;

  const isDark =
    sceneName === "peers-dark" ||
    sceneName === "resume-amber" ||
    sceneName === "mobile-handshake-dark" ||
    sceneName === "verifying-dark";

  const isMobileScene =
    sceneName === "mobile-light" ||
    sceneName === "mobile-receive-light" ||
    sceneName === "mobile-handshake-dark";

  const selfInfo = isMobileScene
    ? {
        device_id: "demo-android-local",
        alias: "Pixel-8",
        os: "android" as const,
        ip: "192.168.1.24",
        port: 53317,
        fingerprint:
          "a1b2c3d4e5f60718293a4b5c6d7e8f9011223344556677889900aabbccddeeff",
        room_code: "010RV7",
        protocol_version: "1.0",
      }
    : {
        device_id: "demo-win-local",
        alias: "Laptop-Kerja",
        os: "windows" as const,
        ip: "192.168.1.12",
        port: 53317,
        fingerprint:
          "8c4f1a9e7b20d53c61e48a91b0f27c3d4e89a21f6c7b309e41d2587f6a10c3e9",
        room_code: "010KP3",
        protocol_version: "1.0",
      };

  const peers = [
    {
      device_id: "demo-peer-pixel",
      alias: "Pixel-8",
      os: "android" as const,
      ip: "192.168.1.24",
      ip_short: ".1.24",
      port: 53317,
      fingerprint: "a1b2c3d4e5f6",
      room_code: "010RV7",
      source: "mdns",
      first_seen_ms: now - 10_000,
      last_seen_ms: now,
      is_new: false,
    },
    {
      device_id: "demo-peer-studio",
      alias: "PC-Desain",
      os: "windows" as const,
      ip: "192.168.1.18",
      ip_short: ".1.18",
      port: 53317,
      fingerprint: "f1e2d3c4b5a6",
      room_code: "010MJ2",
      source: "udp",
      first_seen_ms: now - 12_000,
      last_seen_ms: now,
      is_new: false,
    },
    {
      device_id: "demo-peer-tab",
      alias: "Galaxy-Tab-S9",
      os: "android" as const,
      ip: "192.168.1.31",
      ip_short: ".1.31",
      port: 53317,
      fingerprint: "9876543210ab",
      room_code: "010TZ5",
      source: "manual",
      first_seen_ms: now - 25_000,
      last_seen_ms: now,
      is_new: false,
    },
  ];

  const history = [
    {
      id: "hist-1",
      direction: "receive" as const,
      kind: "folder" as const,
      title: "Dokumentasi-Produk-2026",
      total_size: 2_340_000_000,
      file_count: 14,
      peer_name: "Pixel-8",
      peer_os: "android" as const,
      peer_ip: "192.168.1.24",
      timestamp_ms: now - 18 * 60 * 1000,
      status: "completed" as const,
      sha256_verified: true,
      save_path: "C:\\Users\\User\\Downloads\\LAN-Drop\\Dokumentasi-Produk-2026",
      text_content: null,
    },
    {
      id: "hist-2",
      direction: "send" as const,
      kind: "files" as const,
      title: "Presentasi-Klien-Final.pdf",
      total_size: 48_600_000,
      file_count: 1,
      peer_name: "PC-Desain",
      peer_os: "windows" as const,
      peer_ip: "192.168.1.18",
      timestamp_ms: now - 2 * hour,
      status: "completed" as const,
      sha256_verified: true,
      save_path: "D:\\Dokumen\\Presentasi-Klien-Final.pdf",
      text_content: null,
    },
    {
      id: "hist-3",
      direction: "receive" as const,
      kind: "text" as const,
      title: "Tautan staging lokal: https://staging.internal/release-v1",
      total_size: 56,
      file_count: 1,
      peer_name: "Galaxy-Tab-S9",
      peer_os: "android" as const,
      peer_ip: "192.168.1.31",
      timestamp_ms: now - day - hour,
      status: "completed" as const,
      sha256_verified: true,
      save_path: null,
      text_content: "Tautan staging lokal: https://staging.internal/release-v1",
    },
    {
      id: "hist-4",
      direction: "send" as const,
      kind: "files" as const,
      title: "Backup-Video-RAW.mkv",
      total_size: 6_890_000_000,
      file_count: 1,
      peer_name: "PC-Desain",
      peer_os: "windows" as const,
      peer_ip: "192.168.1.18",
      timestamp_ms: now - 4 * day,
      status: "completed" as const,
      sha256_verified: true,
      save_path: "D:\\Video\\Backup-Video-RAW.mkv",
      text_content: null,
    },
  ];

  const activeStreamingTx: TransferProgressEvent = {
    transfer_id: "demo-tx-stream",
    direction: "send",
    peer_name: "Pixel-8",
    peer_os: "android",
    peer_ip: "192.168.1.24",
    kind: "folder",
    title: "Footage-4K-Acara",
    phase: "transferring",
    bytes_transferred: 3_350_000_000,
    total_bytes: 6_893_000_000,
    percent: 48.6,
    speed_bytes_per_sec: 44_564_480, // 42.5 MB/s
    eta_seconds: 84, // 01:24
    current_file: "clip-02-main.mp4",
    files: [
      {
        file_id: "f1",
        relative_path: "Footage-4K-Acara/clip-01-intro.mp4",
        size: 1_420_000_000,
        bytes_transferred: 1_420_000_000,
        sha256_verified: true,
        sha256: "verified",
        skipped: false,
        saved_path: null,
      },
      {
        file_id: "f2",
        relative_path: "Footage-4K-Acara/clip-02-main.mp4",
        size: 5_473_000_000,
        bytes_transferred: 1_930_000_000,
        sha256_verified: false,
        sha256: null,
        skipped: false,
        saved_path: null,
      },
    ],
    verification_code: "482 917",
    error_message: null,
    resumable: true,
    save_dir: null,
    on_the_fly_folder: true,
    parallel_streams: 4,
  };

  const completedVerifiedTx: TransferProgressEvent = {
    ...activeStreamingTx,
    transfer_id: "demo-tx-done",
    direction: "receive",
    peer_name: "PC-Desain",
    peer_os: "windows",
    title: "Arsip-Render-Final",
    phase: "completed",
    bytes_transferred: 2_684_354_560,
    total_bytes: 2_684_354_560,
    percent: 100,
    speed_bytes_per_sec: 58_720_256,
    eta_seconds: 0,
    resumable: false,
    save_dir: "C:\\Users\\User\\Downloads\\LAN-Drop\\Arsip-Render-Final",
    files: [
      {
        file_id: "f1",
        relative_path: "Arsip-Render-Final/scene-master.exr",
        size: 2_684_354_560,
        bytes_transferred: 2_684_354_560,
        sha256_verified: true,
        sha256: "verified",
        skipped: false,
        saved_path: null,
      },
    ],
  };

  const paused80Tx: TransferProgressEvent = {
    ...activeStreamingTx,
    transfer_id: "demo-tx-paused",
    title: "Backup-Proyek-Studio",
    phase: "paused_disconnected",
    bytes_transferred: 5_514_000_000,
    total_bytes: 6_893_000_000,
    percent: 80,
    speed_bytes_per_sec: 0,
    eta_seconds: null,
    error_message: "Wi-Fi terputus sementara",
    resumable: true,
    files: [
      {
        file_id: "f1",
        relative_path: "Backup-Proyek-Studio/dokumen-brief.pdf",
        size: 245_000_000,
        bytes_transferred: 245_000_000,
        sha256_verified: true,
        sha256: "verified",
        skipped: false,
        saved_path: null,
      },
      {
        file_id: "f2",
        relative_path: "Backup-Proyek-Studio/raw-video-01.mkv",
        size: 6_648_000_000,
        bytes_transferred: 5_269_000_000,
        sha256_verified: false,
        sha256: null,
        skipped: false,
        saved_path: null,
      },
    ],
  };

  const makeOffer = (lowSpace: boolean): IncomingOfferEvent => ({
    offer: {
      transfer_id: "demo-offer-1",
      sender: {
        device_id: "demo-peer-pixel",
        alias: "Pixel-8",
        os: "android",
        ip: "192.168.1.24",
        port: 53317,
        fingerprint: "a1b2c3d4e5f6",
        room_code: "010RV7",
        protocol_version: "1.0",
      },
      kind: "folder",
      root_name: "Rekaman-Lapangan",
      items: [
        {
          id: "f1",
          relative_path: "Rekaman-Lapangan/ringkasan.pdf",
          file_name: "ringkasan.pdf",
          size: 42_000_000,
          is_dir: false,
          compress_on_the_fly: true,
        },
        {
          id: "f2",
          relative_path: "Rekaman-Lapangan/audio-wawancara.wav",
          file_name: "audio-wawancara.wav",
          size: 380_000_000,
          is_dir: false,
          compress_on_the_fly: true,
        },
        {
          id: "f3",
          relative_path: "Rekaman-Lapangan/video-utama.mp4",
          file_name: "video-utama.mp4",
          size: 4_820_000_000,
          is_dir: false,
          compress_on_the_fly: false,
        },
        {
          id: "f4",
          relative_path: "Rekaman-Lapangan/foto-sampul.jpg",
          file_name: "foto-sampul.jpg",
          size: 1_651_000_000,
          is_dir: false,
          compress_on_the_fly: false,
        },
      ],
      total_size: 6_893_000_000, // 6,42 GB (GiB)
      file_count: 4,
      folder_count: 1,
      text_preview: null,
      timeout_secs: 30,
    },
    verification_code: "482 917",
    available_disk_bytes: lowSpace ? 2_254_857_830 : 86_000_000_000, // 2,10 GB when lowSpace
    insufficient_space: lowSpace,
    conflicting_files: lowSpace ? [] : ["Rekaman-Lapangan/ringkasan.pdf"],
    expires_at_ms: now + 24_000,
  });

  const sampleText: ReceivedTextEvent = {
    id: "demo-text-1",
    sender_name: "Pixel-8",
    sender_os: "android",
    sender_ip: "192.168.1.24",
    text: "Link desain revisi terbaru: https://example.org/landrop-revisi-2026",
    urls: ["https://example.org/landrop-revisi-2026"],
    timestamp_ms: now - 2 * 60 * 1000,
  };

  const sampleStaged: SelectedItemSummary[] = [
    {
      id: "demo-stage-1",
      path: "D:\\Dokumen\\Presentasi-Produk-2026.pdf",
      name: "Presentasi-Produk-2026.pdf",
      size: 24_800_000,
      is_dir: false,
      file_count: 1,
    },
    {
      id: "demo-stage-2",
      path: "D:\\Media\\Footage-4K-Acara",
      name: "Footage-4K-Acara",
      size: 6_893_000_000,
      is_dir: true,
      file_count: 4,
    },
  ];

  let activeTransfers: TransferProgressEvent[] = [];
  let pendingOffers: IncomingOfferEvent[] = [];
  let receivedTexts: ReceivedTextEvent[] = [];
  let stagedItems: SelectedItemSummary[] = [];
  let activeView: "send" | "receive" | "history" | "settings" = "send";
  let fallbackOpen = false;
  let expandTray = false;
  let expandOfferFiles = false;

  switch (sceneName) {
    case "peers-light":
      activeTransfers = [activeStreamingTx];
      stagedItems = sampleStaged;
      break;
    case "receive-light":
      activeView = "receive";
      receivedTexts = [sampleText];
      break;
    case "mobile-receive-light":
      activeView = "receive";
      receivedTexts = [sampleText];
      break;
    case "peers-dark":
      activeTransfers = [completedVerifiedTx];
      stagedItems = [sampleStaged[0]];
      break;
    case "handshake":
      pendingOffers = [makeOffer(false)];
      expandOfferFiles = true;
      break;
    case "resume-amber":
      activeTransfers = [paused80Tx];
      expandTray = true;
      break;
    case "qr-modal":
      fallbackOpen = true;
      break;
    case "history":
      activeView = "history";
      break;
    case "settings":
      activeView = "settings";
      break;
    case "mobile-light":
      activeTransfers = [activeStreamingTx];
      stagedItems = [sampleStaged[0]];
      break;
    case "mobile-handshake-dark":
      pendingOffers = [makeOffer(true)];
      break;
    case "verifying-dark":
      activeTransfers = [
        {
          ...activeStreamingTx,
          transfer_id: "demo-tx-verify",
          title: "Arsip-Video-Studio.mkv",
          phase: "verifying_sha256",
          bytes_transferred: 6_893_000_000,
          total_bytes: 6_893_000_000,
          percent: 100,
          speed_bytes_per_sec: 52_428_800,
          eta_seconds: 0,
          current_file: "Arsip-Video-Studio.mkv",
          on_the_fly_folder: false,
        },
      ];
      break;
    default:
      activeTransfers = [activeStreamingTx];
      break;
  }

  return {
    snapshot: {
      self_info: selfInfo,
      network: {
        online: true,
        local_ip: selfInfo.ip,
        network_name: "Kost-5G",
        ip_short: isMobileScene ? ".1.24" : ".1.12",
      },
      peers,
      history,
      settings: {
        alias: selfInfo.alias,
        theme_mode: isDark ? "dark" : "light",
        save_dir: isMobileScene
          ? "/storage/emulated/0/Download/LAN-Drop"
          : "C:\\Users\\User\\Downloads\\LAN-Drop",
        default_conflict_policy: "keep_both",
        chunk_size_kb: 256,
        parallel_streams: 4,
        port: 53317,
      },
      active_transfers: activeTransfers,
      pending_offers: pendingOffers,
      qr_svg: DEMO_QR_SVG,
      qr_payload: JSON.stringify({
        v: 1,
        ip: selfInfo.ip,
        port: selfInfo.port,
        fp: selfInfo.fingerprint,
        name: selfInfo.alias,
        os: selfInfo.os,
        code: selfInfo.room_code,
      }),
    },
    receivedTexts,
    stagedItems,
    activeView,
    fallbackOpen,
    expandTray,
    expandOfferFiles,
  };
}
