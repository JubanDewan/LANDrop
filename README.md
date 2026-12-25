# LANDrop

<p align="center">
  <img src="documentation/00-hero-banner.png" alt="LANDrop Desktop and Android Overview" width="100%" />
</p>

<p align="center">
  <strong><a href="#english">English</a></strong> · <strong><a href="#bahasa-indonesia">Bahasa Indonesia</a></strong> · <strong><a href="documentation/README.md">Visual Gallery</a></strong>
</p>

---

<a id="english"></a>

## English

**LANDrop** is an offline, LAN-first file, folder, and clipboard transfer application built with **Rust** and **Tauri v2** for **Windows** and **Android** (plus a standalone terminal CLI). Devices on the same local Wi-Fi discover each other automatically and transfer data over **TLS 1.3 + HTTP/2** without touching the internet.

### Core Architecture (4 Independent Layers)

<p align="center">
  <img src="documentation/00-architecture-diagram.png" alt="LANDrop 4-Layer Architecture and Encrypted Transfer Pipeline" width="100%" />
</p>

1. **Discovery Engine (`crates/landrop-core/src/discovery.rs`, `identity.rs`)**
   Detects active devices in real time using mDNS (`_dropapp._tcp.local.`) paired with a UDP multicast/broadcast fallback (`224.0.0.167:53318`). Includes a direct connection fallback (QR Code, `IP:Port`, and 6-character Crockford room codes) for public, dorm, or campus Wi-Fi networks that enable AP Isolation.
2. **Security & Handshake (`crates/landrop-core/src/security.rs`, `server.rs`)**
   Generates an ephemeral self-signed ECDSA P-256 TLS certificate per session. Both sender and receiver independently derive an identical 6-digit verification code (SAS) bound to both certificate SHA-256 fingerprints and the transfer ID. Incoming offers display a 30-second Accept/Decline prompt, verify available disk space before accepting, and enforce certificate fingerprint pinning against MITM.
3. **Chunked Streaming, Parallel Multi-Stream & Resume Engine (`crates/landrop-core/src/streaming.rs`, `client.rs`, `storage.rs`)**
   Streams files directly from disk to network in 64 KB to 1 MB chunks with bounded channel backpressure so full files are never loaded into RAM. Supports configurable **Parallel Multi-Stream (`1x` to `16x` lanes)**: files `>= 16 MB` are split into parallel multi-part byte segments over concurrent TLS streams, and folders with many small files upload concurrently via a shared semaphore queue. Uses 64-bit (`u64`) offsets for files larger than 4 GB, calculates full-file SHA-256 checksums, persists exact completed byte ranges in `.landrop_resume` so interrupted transfers resume cleanly even across stream-count changes, and streams folders with on-the-fly deflate compression without temporary `.zip` files.
4. **Swiss Utility UI & CLI (`src-tauri/`, `ui/`, `crates/landrop-cli/`)**
   High-contrast solid-surface interface following Classic Paper (Light) and Deep Obsidian OLED (Dark) color tokens, tabular monospace telemetry (`MB/s`, ETA, IP suffix, 6-digit PIN, SHA-256), instant clipboard/text sharing with URL detection, grouped local history, and a standalone `landrop` CLI.

### Interface Showcase

| Desktop Light (Classic Paper) | Desktop Dark (Deep Obsidian OLED) |
| :---: | :---: |
| ![Desktop Light](documentation/01-desktop-peers-light.png) | ![Desktop Dark](documentation/02-desktop-peers-dark.png) |

| TLS Handshake & Conflict Dialog | 80% Disconnect Resume-First (Amber) |
| :---: | :---: |
| ![TLS Handshake Modal](documentation/03-handshake-tls-modal.png) | ![Resume Disconnected 80%](documentation/04-resume-disconnected-amber.png) |

| AP Isolation QR Code (Receive) | AP Isolation Direct Connect (Send) |
| :---: | :---: |
| ![AP Isolation QR Modal](documentation/05-ap-isolation-qr-modal.png) | ![AP Isolation Connect Tab](documentation/11-ap-isolation-connect-tab.png) |

| Instant Text & Clipboard Composer | SHA-256 Verification State |
| :---: | :---: |
| ![Text Composer Modal](documentation/10-text-composer-modal.png) | ![Verifying SHA-256](documentation/12-desktop-verifying-sha256.png) |

| Grouped Transfer History | Settings & Theme Control |
| :---: | :---: |
| ![Transfer History](documentation/06-history-grouped-light.png) | ![Settings and Theme](documentation/07-settings-theme-light.png) |

| Mobile Android (Classic Paper) | Android Low-Disk Bottom Sheet (OLED Dark) |
| :---: | :---: |
| <img src="documentation/08-mobile-android-light.png" alt="Android Mobile Light" width="280" /> | <img src="documentation/09-mobile-handshake-dark.png" alt="Android Handshake Dark" width="280" /> |

### Project Structure

```text
LANDrop/
├── crates/
│   ├── landrop-core/      # Pure Rust transfer, TLS, mDNS/UDP discovery, streaming & resume engine
│   └── landrop-cli/       # Standalone terminal CLI (`landrop`)
├── src-tauri/             # Tauri v2 backend (Windows desktop & Android mobile library target)
├── ui/                    # React + TypeScript + Vite Swiss Utility frontend
├── documentation/         # High-DPI showcase visuals and UI gallery
├── DESIGN.md              # Color tokens, typography, and design decisions
└── Cargo.toml             # Rust workspace manifest
```

### Quick Start

#### 1. Run CLI Transfers (Terminal to Terminal)

```powershell
# Terminal 1: start encrypted receiver
cargo run --bin landrop -- receive --port 53317

# Terminal 2: send files or folders directly (configurable parallel streams: 1..=16)
cargo run --bin landrop -- send 127.0.0.1:53317 .\sample.bin --streams 8

# Resume an interrupted transfer using its transfer ID
cargo run --bin landrop -- send 127.0.0.1:53317 .\sample.bin --transfer-id <TRANSFER_ID>

# Send instant text/clipboard message
cargo run --bin landrop -- send-text 127.0.0.1:53317 "Meeting link: https://example.org"

# Scan active LANDrop peers on local Wi-Fi
cargo run --bin landrop -- peers
```

#### 2. Run & Package Desktop / Android App (Tauri v2)

```powershell
Set-Location ui
npm.cmd install
npm.cmd run build

# Run desktop app in development mode
npx.cmd tauri dev

# Build Windows installer (.exe / .msi)
npx.cmd tauri build

# Initialize and build Android APK (requires Android SDK/NDK + Rust Android targets)
npx.cmd tauri android init
npx.cmd tauri android build
```

#### 3. Run Automated Tests (Unit + Hardening Suite)

```powershell
cargo test --workspace
```

The hardening suite (`crates/landrop-core/tests/hardening_tests.rs`) verifies:
- Filename collision policies (`KeepBoth`, `Overwrite`, `Skip`)
- Insufficient disk space rejection before data transfer starts
- Abrupt connection drop at 80% followed by offset/range persistence and full resume to 100% with SHA-256 verification (both single-stream and multi-part 6-stream -> 10-stream resume)
- Parallel 8-stream multi-part transfer of a 20 MB file and 10-stream concurrent queue transfer of 32 small files with per-file SHA-256 verification
- On-the-fly nested folder streaming (including empty directories) without creating temporary `.zip` archives
- 64-bit (`u64`) > 4 GB offset safety and multi-chunk streaming
- Approval rejection, 30-second timeout, symmetric 6-digit SAS code matching, and TLS certificate pinning (anti-MITM)
- AP Isolation QR/Room Code direct connection and instant text/URL transfer

---

<a id="bahasa-indonesia"></a>

## Bahasa Indonesia

**LANDrop** adalah aplikasi transfer file, folder, dan teks/clipboard berbasis jaringan lokal (**LAN-first**) menggunakan **Rust** dan **Tauri v2** untuk **Windows** dan **Android**, dilengkapi pula dengan aplikasi terminal CLI. Perangkat dalam satu Wi-Fi saling menemukan secara otomatis dan mengirim data terenkripsi **TLS 1.3 + HTTP/2** sepenuhnya offline tanpa melewati internet.

### Empat Modul Inti

1. **Discovery Engine (`crates/landrop-core/src/discovery.rs`, `identity.rs`)**
   Mendeteksi perangkat yang sedang membuka LANDrop secara real-time memakai mDNS (`_dropapp._tcp.local.`) dan fallback UDP Multicast/Broadcast (`224.0.0.167:53318`). Tersedia jalur koneksi langsung (QR Code, `IP:Port`, dan Kode Ruang 6 karakter) untuk jaringan Wi-Fi kos, kampus, atau publik yang mengaktifkan AP Isolation.
2. **Security & Handshake (`crates/landrop-core/src/security.rs`, `server.rs`)**
   Menghasilkan sertifikat TLS ephemeral (ECDSA P-256 self-signed) di setiap sesi. Pengirim dan penerima menghitung kode verifikasi 6 digit yang identik dari fingerprint sertifikat kedua pihak serta transfer ID, disertai modal Terima/Tolak berbatas waktu 30 detik, pemeriksaan sisa kapasitas disk sebelum menerima, dan *certificate pinning* untuk mencegah MITM.
3. **Chunked Streaming, Parallel Multi-Stream & Resume Engine (`crates/landrop-core/src/streaming.rs`, `client.rs`, `storage.rs`)**
   Mengalirkan file langsung dari disk ke jaringan dalam potongan 64 KB sampai 1 MB tanpa memuat seluruh file ke RAM. Mendukung **Parallel Multi-Stream (`1x` sampai `16x` jalur)**: file `>= 16 MB` otomatis dipecah menjadi beberapa segmen paralel lewat koneksi TLS terpisah, sementara folder berisi banyak file kecil dikirim bersamaan lewat antrean paralel. Menggunakan offset 64-bit (`u64`) untuk file di atas 4 GB, verifikasi checksum SHA-256 penuh, penyimpanan rentang byte di `.landrop_resume` agar resume tetap akurat meski jumlah jalur diubah, serta kompresi deflate *on-the-fly* untuk folder tanpa file `.zip` sementara.
4. **Antarmuka Swiss Utility & CLI (`src-tauri/`, `ui/`, `crates/landrop-cli/`)**
   Antarmuka kontras tinggi dengan palet **Classic Paper** (mode terang) dan **Deep Obsidian OLED** (mode gelap), angka telemetri monospace `tabular-nums` (`MB/s`, ETA, IP singkat, kode 6 digit, SHA-256), kirim teks/clipboard dengan deteksi URL otomatis, riwayat transfer terkelompok, dan binary CLI `landrop`.

Lihat galeri dokumentasi visual lengkap beserta penjelasan tiap layar di [documentation/README.md](documentation/README.md).

### Cara Menjalankan

```powershell
# 1. Jalankan pengujian otomatis (unit + skenario buruk Fase 4)
cargo test --workspace

# 2. Jalankan CLI penerima & pengirim
cargo run --bin landrop -- receive --port 53317
cargo run --bin landrop -- send 127.0.0.1:53317 .\contoh.bin --streams 8

# 3. Jalankan aplikasi desktop Tauri v2
Set-Location ui
npm.cmd install
npx.cmd tauri dev

# 4. Build installer Windows (.exe/.msi) atau APK Android
npx.cmd tauri build
npx.cmd tauri android init
npx.cmd tauri android build
```

### Filter Repositori GitHub (`.gitignore`)

Agar repositori tetap ringan, bersih, dan aman:
- **Dipush ke GitHub**: kode sumber Rust (`crates/`, `src-tauri/src/`, `src-tauri/capabilities/`, `src-tauri/icons/`, `tauri.conf.json`), kode frontend (`ui/src/`, `ui/index.html`, konfigurasi Vite/TS), lockfile (`Cargo.lock`, `ui/package-lock.json`), panduan desain (`DESIGN.md`), dan gambar dokumentasi (`documentation/`).
- **Diabaikan (tidak dipush)**: hasil kompilasi besar (`target/`, `src-tauri/target/`, `ui/node_modules/`, `ui/dist/`, `src-tauri/gen/`), binary installer (`*.exe`, `*.msi`, `*.apk`, `*.aab`), file kredensial/key signing (`*.env`, `*.pem`, `*.key`, `*.keystore`, `*.jks`), serta state runtime lokal (`.landrop_resume/`, `*.part`, `settings.json`, `history.json`).

## License

MIT
