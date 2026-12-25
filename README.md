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

**LANDrop** is an offline, LAN-first file, folder, and clipboard transfer application built with **Rust** and **Tauri v2** for **Windows** and **Android**, plus a standalone terminal **CLI** (`landrop`). Devices on the same local Wi-Fi discover each other automatically and stream data over **TLS 1.3 + HTTP/2** without touching the internet.

### Core Architecture (4 Independent Layers)

<p align="center">
  <img src="documentation/00-architecture-diagram.png" alt="LANDrop 4-Layer Architecture and Encrypted Transfer Pipeline" width="100%" />
</p>

1. **Discovery Engine (`crates/landrop-core/src/discovery.rs`, `identity.rs`)**
   - Dual real-time local discovery using **mDNS (`_dropapp._tcp.local.`)** and **UDP Multicast/Broadcast (`224.0.0.167:53318` + directed subnet broadcast)** with 2.5s heartbeats, active manual refresh announce, `Goodbye` packets on exit, and 12s peer expiry.
   - Live self-identity status pill (device alias, Wi-Fi SSID / offline indicator, last two IPv4 octets) and Android `WifiManager.MulticastLock` support.
   - **AP Isolation Bypass**: Direct connection via offline **QR Code SVG**, **6-character Crockford room code** (reconstructs local `IP:Port` on the same `/16` subnet without an internet server), `IP:Port`, or `landrop://` URI.
2. **Security & Handshake (`crates/landrop-core/src/security.rs`, `server.rs`)**
   - Per-session ephemeral self-signed **ECDSA P-256** TLS 1.3 certificates over HTTP/2 (ALPN `h2`).
   - Symmetric **6-digit SAS verification code** derived independently by sender and receiver from both certificate SHA-256 fingerprints and the transfer ID, paired with strict certificate fingerprint pinning against MITM.
   - **30-second Accept/Decline modal** (Desktop dialog / Android Bottom Sheet) with expandable file list, automatic **available disk space check** (disables Accept and returns HTTP `507` when storage is insufficient), and strict relative path sanitization against path traversal.
3. **Chunked Streaming, Parallel Multi-Stream & Resume Engine (`crates/landrop-core/src/streaming.rs`, `client.rs`, `storage.rs`)**
   - Streams files directly from disk in **64 KB to 1 MB** chunks with bounded channel backpressure (never buffers entire files into RAM) and 64-bit (`u64`) offsets safe for files larger than 4 GB.
   - **Parallel Multi-Stream (`1x` to `16x` lanes)**:
     - Files `>= 16 MB` are split into parallel multi-part byte segments transferred across concurrent TLS streams and written directly to disjoint offsets in the receiver `.part` file.
     - Folders with many small files upload concurrently through a shared semaphore file queue (`Parallel File Queue`).
   - **On-the-fly Folder Streaming**: Transfers nested directories and empty folders with per-chunk deflate compression (automatically skipping already-compressed formats like `.mp4`, `.jpg`, `.zip`) without creating temporary `.zip` archives on disk.
   - **Range-Based Resume & SHA-256 Verification**: Saves exact completed byte ranges in `.landrop_resume/<transfer_id>/checkpoint.json`. On Wi-Fi drops, switches to a warm Amber *Resume-First* state, retries automatically, and resumes only missing byte gaps (even if the user changes the parallel stream count) before verifying the full-file SHA-256 digest.
4. **Dedicated Pengirim / Penerima UI, Android Storage Bridge & CLI (`src-tauri/`, `ui/`, `crates/landrop-cli/`)**
   - **4-tab navigation** (`Pengirim`, `Penerima`, `Riwayat`, `Pengaturan`) on both desktop top navigation and mobile bottom navigation.
   - **Pengirim (Sender)**: Stage one or multiple files/folders with visible names, sizes, and total queue summary, then send in one click to any active peer (supports Android SAF `content://` URI streaming via `tauri-plugin-fs` and direct desktop drag-and-drop).
   - **Penerima (Receiver)**: Live TLS readiness card, automatic saving to **`Downloads/LAN-Drop`** (auto-created on both Windows and Android via `MediaStore.Downloads` or direct storage access), embedded offline QR Code, 6-character Room Code, `IP:Port`, and incoming clipboard text cards.
   - High-contrast **Classic Paper (Light)** and **Deep Obsidian OLED (Dark)** themes controlled from Settings (`Sistem / Terang / Gelap`), `tabular-nums` monospace live telemetry (`MB/s`, ETA, bytes, PIN, SHA-256), and native Android edge-to-edge system bar inset handling.

### Interface Showcase

| Desktop Pengirim (Classic Paper Light) | Desktop Pengirim (Deep Obsidian Dark) |
| :---: | :---: |
| ![Desktop Pengirim Light](documentation/01-desktop-peers-light.png) | ![Desktop Pengirim Dark](documentation/02-desktop-peers-dark.png) |

| Desktop Penerima (QR, Room Code & `Downloads/LAN-Drop`) | TLS Handshake & Conflict Dialog |
| :---: | :---: |
| ![Desktop Penerima Light](documentation/13-desktop-receive-light.png) | ![TLS Handshake Modal](documentation/03-handshake-tls-modal.png) |

| 80% Disconnect Resume-First (Amber) | SHA-256 Verification State |
| :---: | :---: |
| ![Resume Disconnected 80%](documentation/04-resume-disconnected-amber.png) | ![Verifying SHA-256](documentation/12-desktop-verifying-sha256.png) |

| AP Isolation QR Code (Receive Tab) | AP Isolation Direct Connect (Send Tab) |
| :---: | :---: |
| ![AP Isolation QR Modal](documentation/05-ap-isolation-qr-modal.png) | ![AP Isolation Connect Tab](documentation/11-ap-isolation-connect-tab.png) |

| Instant Text & Clipboard Composer | Grouped Transfer History |
| :---: | :---: |
| ![Text Composer Modal](documentation/10-text-composer-modal.png) | ![Transfer History](documentation/06-history-grouped-light.png) |

| Settings, Theme & Multi-Stream (`1x` - `16x`) | Mobile Android (Pengirim / Penerima / Low-Disk) |
| :---: | :---: |
| ![Settings and Theme](documentation/07-settings-theme-light.png) | <img src="documentation/08-mobile-android-light.png" alt="Android Pengirim" width="170" /> <img src="documentation/14-mobile-receive-light.png" alt="Android Penerima" width="170" /> <img src="documentation/09-mobile-handshake-dark.png" alt="Android Handshake Dark" width="170" /> |

### Project Structure

```text
LANDrop/
├── crates/
│   ├── landrop-core/      # Pure Rust transfer, TLS, mDNS/UDP discovery, parallel streaming & resume engine
│   └── landrop-cli/       # Standalone terminal CLI (`landrop`)
├── src-tauri/             # Tauri v2 backend (Windows desktop & Android mobile library entry)
├── ui/                    # React + TypeScript + Vite Swiss Utility frontend
├── documentation/         # High-DPI showcase visuals and UI gallery (16 PNGs)
├── DESIGN.md              # Color tokens, typography, and design decisions
└── Cargo.toml             # Rust workspace manifest and release profile
```

### Quick Start & Building

#### 1. CLI Transfers (Terminal to Terminal)

```powershell
# Terminal 1: start encrypted receiver
cargo run --bin landrop -- receive --port 53317

# Terminal 2: send files or folders with configurable parallel streams (1..=16)
cargo run --bin landrop -- send 127.0.0.1:53317 .\sample.bin --streams 8

# Resume an interrupted transfer using its transfer ID
cargo run --bin landrop -- send 127.0.0.1:53317 .\sample.bin --transfer-id <TRANSFER_ID> --streams 8

# Send instant text / clipboard message
cargo run --bin landrop -- send-text 127.0.0.1:53317 "Meeting link: https://example.org"

# Scan active LANDrop peers on local Wi-Fi
cargo run --bin landrop -- peers
```

#### 2. Desktop App (Windows `.exe` / NSIS Installer)

```powershell
Set-Location ui
npm.cmd install
Set-Location ..

# Development mode
.\ui\node_modules\.bin\tauri.cmd dev

# Release Windows NSIS installer (bundles landrop-app.exe + WebView2Loader.dll)
.\ui\node_modules\.bin\tauri.cmd build --bundles nsis
```

> **MinGW (`x86_64-pc-windows-gnu`) build notes:**
> - When compiling for Windows GNU, set `crate-type = ["rlib"]` in `src-tauri/Cargo.toml` during desktop builds to avoid the Windows PE DLL 65,535 export ordinal limit, then restore `["staticlib", "cdylib", "rlib"]` when building Android.
> - If distributing the standalone portable `LANDrop.exe` outside the NSIS installer, keep `target/release/WebView2Loader.dll` in the same folder next to the `.exe` (the NSIS installer bundles it automatically).
> - Allow local network access in Windows Defender Firewall on first launch so LAN devices can reach mDNS/UDP and TLS port `53317`.

#### 3. Android App (`.apk`)

Prerequisites: Android SDK + NDK, JDK 21, and Rust Android target (`rustup target add aarch64-linux-android`).

```powershell
# Generate Android Gradle project (requires crate-type = ["staticlib", "cdylib", "rlib"] in src-tauri/Cargo.toml)
.\ui\node_modules\.bin\tauri.cmd android init --ci

# Build optimized ARM64 release APK
.\ui\node_modules\.bin\tauri.cmd android build --apk --target aarch64 --ci
```

After building the unsigned release APK, zipalign (`zipalign -f -p 4`) and sign it using Android SDK `apksigner` before installing on Android devices.

#### 4. Automated Test Suite (18 Tests)

```powershell
cargo test -p landrop-core -p landrop-cli
```

Covers 7 unit tests and 11 integration hardening tests (`crates/landrop-core/tests/hardening_tests.rs`):
- Filename collision policies (`KeepBoth`, `Overwrite`, `Skip`) and path traversal rejection
- Insufficient disk space rejection before data transfer starts
- Single-stream 80% disconnect -> offset persistence -> 100% resume + SHA-256 verification
- Parallel 8-stream multi-part transfer of a 20 MB file + SHA-256 verification
- Parallel 6-stream disconnect -> range persistence -> resume with 10 streams filling only missing byte gaps + SHA-256 verification
- Parallel 10-stream file queue transfer of 32 nested small files + empty folders + per-file SHA-256 verification
- On-the-fly folder streaming without temporary `.zip` files
- 64-bit (`u64`) > 4 GB offset/range math and multi-chunk streaming
- Approval rejection, 30s timeout, symmetric 6-digit SAS verification code, TLS fingerprint pinning (anti-MITM), and AP Isolation QR/Room Code + text/URL delivery

---

<a id="bahasa-indonesia"></a>

## Bahasa Indonesia

**LANDrop** adalah aplikasi transfer file, folder, dan teks/clipboard berbasis jaringan lokal (**LAN-first**) menggunakan **Rust** dan **Tauri v2** untuk **Windows** dan **Android**, dilengkapi pula dengan aplikasi terminal CLI (`landrop`). Perangkat dalam satu Wi-Fi saling menemukan otomatis dan mengalirkan data terenkripsi **TLS 1.3 + HTTP/2** sepenuhnya offline tanpa menyentuh internet.

### Fitur Lengkap & Empat Modul Inti

1. **Discovery Engine (`crates/landrop-core/src/discovery.rs`, `identity.rs`)**
   - Penemuan perangkat real-time ganda memakai **mDNS (`_dropapp._tcp.local.`)** dan **UDP Multicast/Broadcast (`224.0.0.167:53318` + broadcast subnet terarah)** lengkap dengan *heartbeat* 2,5 detik, tombol segarkan aktif, sinyal `Goodbye` saat keluar, dan `WifiManager.MulticastLock` untuk Android.
   - Pil status identitas langsung (nama perangkat, nama Wi-Fi / offline, 2 segmen akhir IP seperti `.1.18`) serta ikon OS.
   - **Bypass AP Isolation**: Sambung langsung memakai **QR Code SVG offline**, **Kode Ruang 6 karakter** (merekonstruksi `IP:Port` lokal pada subnet `/16` yang sama tanpa server internet), alamat `IP:Port`, atau tautan `landrop://`.
2. **Security & Handshake (`crates/landrop-core/src/security.rs`, `server.rs`)**
   - Sertifikat ephemeral self-signed **ECDSA P-256** per sesi pada koneksi **TLS 1.3 + HTTP/2**.
   - **Kode Verifikasi 6 Digit (SAS)** yang identik di layar pengirim dan penerima dari hash fingerprint kedua sertifikat + `transfer_id`, ditambah *certificate pinning* anti-MITM.
   - **Modal Persetujuan 30 Detik** (Dialog Windows / Bottom Sheet Android) dengan accordion daftar file, **cek kapasitas disk otomatis** sebelum menerima (menonaktifkan tombol Terima & menolak dengan HTTP `507` jika penuh), serta proteksi ketat terhadap *path traversal*.
3. **Chunked Streaming, Parallel Multi-Stream & Resume Engine (`crates/landrop-core/src/streaming.rs`, `client.rs`, `storage.rs`)**
   - Streaming potongan **64 KB sampai 1 MB** dengan memori konstan (tidak memuat seluruh file ke RAM) dan offset 64-bit (`u64`) aman untuk file di atas 4 GB.
   - **Parallel Multi-Stream (`1x` sampai `16x` jalur)**:
     - File besar (`>= 16 MB`) otomatis dipecah menjadi beberapa segmen byte paralel via koneksi TLS terpisah dan langsung ditulis ke offset masing-masing di file `.part` penerima.
     - Folder berisi banyak file kecil dikirim bersamaan lewat antrean paralel (*Parallel File Queue*).
   - **Folder On-the-Fly Tanpa `.zip` Sementara**: Mengirim struktur subfolder bersarang beserta folder kosong dengan kompresi deflate *on-the-fly* per chunk (melewati format terkompresi seperti `.mp4`, `.jpg`, `.zip`).
   - **Resume Berbasis Rentang Byte & Verifikasi SHA-256**: Menyimpan rentang byte selesai di `.landrop_resume`. Saat Wi-Fi putus, panel beralih ke state Amber *Resume-First* dengan tombol **Lanjutkan** yang hanya mengirim celah byte yang hilang (tetap cocok meski jumlah jalur diubah), lalu memverifikasi checksum SHA-256 penuh sebelum disimpan.
4. **Mode Pengirim & Penerima, Folder `Downloads/LAN-Drop` & CLI (`src-tauri/`, `ui/`, `crates/landrop-cli/`)**
   - **Navigasi 4 tab jelas** (`Pengirim`, `Penerima`, `Riwayat`, `Pengaturan`) di navbar atas desktop maupun bilah bawah Android.
   - **Tab Pengirim**: Antrean muatan file/folder dengan pratinjau nama & ukuran asli, dukungan penuh streaming URI `content://` Android lewat `tauri-plugin-fs`, serta tombol kirim cepat ke perangkat aktif.
   - **Tab Penerima**: Status perangkat penerima TLS 1.3, QR Code & Kode Ruang langsung, kartu teks/clipboard masuk, serta penyimpanan otomatis ke folder **`Downloads/LAN-Drop`** (otomatis dibuat di Windows dan Android via `MediaStore.Downloads` atau akses penyimpanan langsung).
   - Tema **Classic Paper (Terang)** dan **Deep Obsidian OLED (Gelap)** dari **Pengaturan** (`Sistem`, `Terang`, `Gelap`), angka telemetri `tabular-nums`, dan proteksi *window insets* Android agar header tidak tertabrak status bar sistem.

Lihat galeri dokumentasi visual lengkap beserta penjelasan seluruh 16 gambar di [documentation/README.md](documentation/README.md).

### Cara Menjalankan & Build

```powershell
# 1. Jalankan seluruh 18 tes otomatis (7 unit + 11 skenario buruk & paralel)
cargo test -p landrop-core -p landrop-cli

# 2. Jalankan CLI penerima & pengirim
cargo run --bin landrop -- receive --port 53317
cargo run --bin landrop -- send 127.0.0.1:53317 .\contoh.bin --streams 8

# 3. Jalankan mode pengembangan desktop Tauri v2
.\ui\node_modules\.bin\tauri.cmd dev

# 4. Build installer Windows (.exe NSIS, otomatis menyertakan WebView2Loader.dll)
.\ui\node_modules\.bin\tauri.cmd build --bundles nsis

# 5. Inisialisasi & build Android ARM64 APK
.\ui\node_modules\.bin\tauri.cmd android init --ci
.\ui\node_modules\.bin\tauri.cmd android build --apk --target aarch64 --ci
```

> **Catatan Build & Pemasangan**:
> - Pada Windows toolchain MinGW (`x86_64-pc-windows-gnu`), gunakan `crate-type = ["rlib"]` di `src-tauri/Cargo.toml` saat build desktop agar tidak terbentur batas 65.535 simbol ekspor PE DLL, lalu kembalikan ke `["staticlib", "cdylib", "rlib"]` saat build Android.
> - Untuk menjalankan versi portabel `LANDrop.exe` di luar installer NSIS, pastikan `WebView2Loader.dll` selalu berada di folder yang sama dengan file `.exe`.
> - Untuk pemasangan `.apk` di HP Android, lakukan `zipalign` dan tanda tangan (`apksigner`) terlebih dahulu pada file `-unsigned.apk` hasil build release.

### Filter Repositori GitHub (`.gitignore`)

Agar repositori tetap bersih, ringan, dan aman:
- **Dipush ke GitHub**: kode sumber Rust (`crates/`, `src-tauri/src/`, `src-tauri/capabilities/`, `src-tauri/icons/`, `tauri.conf.json`), kode frontend (`ui/src/`, `ui/index.html`, konfigurasi Vite/TS), lockfile (`Cargo.lock`, `ui/package-lock.json`), panduan desain (`DESIGN.md`), dan gambar dokumentasi (`documentation/`).
- **Diabaikan (tidak dipush ke Git; binary rilis diunggah lewat GitHub Releases)**: hasil kompilasi besar (`target/`, `src-tauri/target/`, `ui/node_modules/`, `ui/dist/`, `src-tauri/gen/`, `dist-release/`), installer/binary (`*.exe`, `*.msi`, `*.apk`, `*.idsig`, `*.aab`), file sensitif/signing key (`.env*`, `*.pem`, `*.key`, `*.keystore`, `*.jks`), serta state runtime lokal (`.landrop_resume/`, `*.part`, `settings.json`, `history.json`).

## License

MIT
