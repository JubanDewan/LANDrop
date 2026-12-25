# Dokumentasi Visual & Demo LANDrop

Kumpulan gambar pengenalan, diagram arsitektur, dan tangkapan layar antarmuka nyata LANDrop (gaya Swiss Utility & Kontras Tinggi) pada platform Desktop (Windows) dan Mobile (Android) untuk mode terang Classic Paper (`#F7F7F5`) maupun mode gelap Deep Obsidian OLED (`#0A0A0B`).

## Pengenalan & Arsitektur

### Banner Pengenalan Produk
![Banner pengenalan LANDrop](00-hero-banner.png)

### Arsitektur 4 Lapisan & Alur Transfer Terenkripsi
![Diagram arsitektur LANDrop](00-architecture-diagram.png)

---

## Tangkapan Layar Antarmuka

### 1. Tab Pengirim Desktop (Mode Terang - Classic Paper)
Menampilkan navigasi 4 tab (`Pengirim`, `Penerima`, `Riwayat`, `Pengaturan`), panel antrean **1. Muatan yang Akan Dikirim** lengkap dengan daftar file/folder dan total ukuran, daftar **2. Pilih Penerima di Jaringan Lokal**, serta panel transfer non-blocking di bagian bawah dengan telemetri `tabular-nums` (`42.5 MB/s`, ETA, dan label jalur paralel).

![Tab Pengirim desktop mode terang](01-desktop-peers-light.png)

### 2. Tab Pengirim Desktop (Mode Gelap - Deep Obsidian OLED)
Tampilan ramah layar OLED yang otomatis mengikuti preferensi sistem atau diatur lewat Pengaturan, memperlihatkan antrean kirim serta panel transfer selesai lengkap dengan perisai hijau **Terverifikasi** setelah checksum SHA-256 cocok.

![Tab Pengirim desktop mode gelap](02-desktop-peers-dark.png)

### 3. Tab Penerima Desktop (Mode Penerima, QR & `Downloads/LAN-Drop`)
Layar khusus penerima menampilkan identitas perangkat online, lencana `TLS 1.3 Siap`, lokasi penyimpanan otomatis `Downloads/LAN-Drop` dengan tombol **Buka Folder**, kartu pesan teks/clipboard masuk, serta QR Code, Kode Ruang 6 karakter, dan `IP:Port` lokal.

![Tab Penerima desktop mode terang](13-desktop-receive-light.png)

### 4. Modal Persetujuan Handshake TLS & Resolusi Bentrok Nama File
Saat permintaan transfer masuk, penerima melihat bar hitung mundur 30 detik di tepi atas, kode verifikasi TLS 6 digit (`482 917`) untuk dicocokkan dengan pengirim, ringkasan muatan beserta accordion daftar file, serta pilihan resolusi bentrok nama file dengan default aman **Simpan Keduanya**.

![Modal persetujuan TLS dan konflik nama file](03-handshake-tls-modal.png)

### 5. State Koneksi Terputus di 80% (Resume-First Amber UX)
Jika Wi-Fi terputus di tengah pengiriman file berukuran besar, kartu beralih ke warna Amber hangat yang menunjukkan offset tersimpan, rincian per file, serta tombol manual **Lanjutkan** dan **Batalkan** tanpa membuang data yang sudah terkirim.

![Panel transfer putus 80 persen yang dapat dilanjutkan](04-resume-disconnected-amber.png)

### 6. Koneksi Langsung QR & Kode Ruang (Bypass AP Isolation - Tab Terima)
Saat jaringan Wi-Fi kos, kampus, atau publik memblokir broadcast/mDNS antar-klien, penerima dapat menampilkan QR Code, Kode Ruang 6 karakter, dan alamat `IP:Port` lokal.

![Modal QR Code dan Kode Ruang AP Isolation](05-ap-isolation-qr-modal.png)

### 7. Koneksi Langsung Manual (Bypass AP Isolation - Tab Kirim)
Pengirim dapat memasukkan `IP:Port`, Kode Ruang 6 karakter pada subnet yang sama, tautan `landrop://`, atau teks JSON QR untuk langsung menghubungkan perangkat.

![Tab input IP dan Kode Ruang AP Isolation](11-ap-isolation-connect-tab.png)

### 8. Pengiriman Teks & Clipboard Instan (AirDrop+)
Dialog kirim teks menyediakan tombol pintas **Tempel dari Clipboard** agar pengguna dapat mengirim catatan, token, atau tautan dalam satu klik.

![Modal kirim teks dan clipboard](10-text-composer-modal.png)

### 9. Indikator Verifikasi Integritas SHA-256
Saat transfer file mencapai 100%, panel menampilkan status `Memverifikasi SHA-256...` sebelum mengonfirmasi file utuh dan menyimpannya ke folder tujuan.

![Status verifikasi SHA-256](12-desktop-verifying-sha256.png)

### 10. Riwayat Transfer Terkelompok
Riwayat lokal dikelompokkan berdasarkan **Hari Ini**, **Kemarin**, dan **Lebih Lama** dengan penanda arah kirim (`↗`) atau terima (`↙`), ukuran file tabular, status verifikasi SHA-256, serta aksi cepat Buka Folder atau Salin Teks.

![Riwayat transfer terkelompok](06-history-grouped-light.png)

### 11. Pengaturan Perangkat, Tema & Multi-Stream (`1x` - `16x`)
Halaman Pengaturan memuat pemilih tema satu baris (`Sistem`, `Terang`, `Gelap`), nama perangkat, folder tujuan `Downloads/LAN-Drop`, kebijakan default konflik file, ukuran chunk streaming, pemilih jumlah jalur paralel `1x` sampai `16x`, serta identitas sesi TLS ephemeral.

![Pengaturan perangkat dan tema](07-settings-theme-light.png)

### 12. Antarmuka Mobile Android - Tab Pengirim (Mode Terang)
Tata letak responsif dengan bilah navigasi bawah 4 tab (`Pengirim`, `Penerima`, `Riwayat`, `Pengaturan`), tombol sentuh minimal 44px, antrean file siap kirim, dan panel progres transfer.

![Antarmuka mobile Android tab Pengirim](08-mobile-android-light.png)

### 13. Antarmuka Mobile Android - Tab Penerima (`Downloads/LAN-Drop`)
Tampilan penerima di Android yang menampilkan status online, folder bawaan `/storage/emulated/0/Download/LAN-Drop`, pesan teks/clipboard masuk, serta QR & Kode Ruang.

![Antarmuka mobile Android tab Penerima](14-mobile-receive-light.png)

### 14. Bottom Sheet Handshake Android & Peringatan Penyimpanan Penuh
Pada perangkat mobile, persetujuan masuk tampil sebagai Bottom Sheet. Jika kapasitas penyimpanan tidak mencukupi ukuran muatan, banner peringatan muncul dan tombol **Terima** dinonaktifkan sebelum transfer dimulai.

![Bottom sheet Android dengan peringatan ruang disk penuh](09-mobile-handshake-dark.png)
