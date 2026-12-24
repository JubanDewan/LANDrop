# Dokumentasi Visual & Demo LANDrop

Kumpulan gambar pengenalan, diagram arsitektur, dan tangkapan layar antarmuka nyata LANDrop (gaya Swiss Utility & Kontras Tinggi) pada platform Desktop (Windows) dan Mobile (Android) untuk mode terang Classic Paper (`#F7F7F5`) maupun mode gelap Deep Obsidian OLED (`#0A0A0B`).

## Pengenalan & Arsitektur

### Banner Pengenalan Produk
![Banner pengenalan LANDrop](00-hero-banner.png)

### Arsitektur 4 Lapisan & Alur Transfer Terenkripsi
![Diagram arsitektur LANDrop](00-architecture-diagram.png)

---

## Tangkapan Layar Antarmuka

### 1. Layar Utama Desktop (Mode Terang - Classic Paper)
Menampilkan status identitas real-time di Wi-Fi lokal (`Terlihat di Wi-Fi "Kost-5G"`), daftar perangkat aktif lengkap dengan ikon OS dan 2 segmen akhir IP, kartu teks/clipboard masuk dengan aksi cepat Salin dan Buka Tautan, serta panel transfer non-blocking di bagian bawah dengan telemetri `tabular-nums` (`42.5 MB/s`, ETA, dan progres streaming folder langsung).

![Layar utama desktop mode terang](01-desktop-peers-light.png)

### 2. Layar Utama Desktop (Mode Gelap - Deep Obsidian OLED)
Tampilan ramah layar OLED yang otomatis mengikuti preferensi sistem atau diatur lewat Pengaturan, memperlihatkan panel transfer selesai lengkap dengan perisai hijau **Terverifikasi** setelah checksum SHA-256 cocok.

![Layar utama desktop mode gelap](02-desktop-peers-dark.png)

### 3. Modal Persetujuan Handshake TLS & Resolusi Bentrok Nama File
Saat permintaan transfer masuk, penerima melihat bar hitung mundur 30 detik di tepi atas, kode verifikasi TLS 6 digit (`482 917`) untuk dicocokkan dengan pengirim, ringkasan muatan beserta accordion daftar file, serta pilihan resolusi bentrok nama file dengan default aman **Simpan Keduanya**.

![Modal persetujuan TLS dan konflik nama file](03-handshake-tls-modal.png)

### 4. State Koneksi Terputus di 80% (Resume-First Amber UX)
Jika Wi-Fi terputus di tengah pengiriman file berukuran besar, kartu beralih ke warna Amber hangat yang menunjukkan offset tersimpan, rincian per file, serta tombol manual **Lanjutkan** dan **Batalkan** tanpa membuang data yang sudah terkirim.

![Panel transfer putus 80 persen yang dapat dilanjutkan](04-resume-disconnected-amber.png)

### 5. Koneksi Langsung QR & Kode Ruang (Bypass AP Isolation - Tab Terima)
Saat jaringan Wi-Fi kos, kampus, atau publik memblokir broadcast/mDNS antar-klien, penerima dapat menampilkan QR Code, Kode Ruang 6 karakter, dan alamat `IP:Port` lokal.

![Modal QR Code dan Kode Ruang AP Isolation](05-ap-isolation-qr-modal.png)

### 6. Koneksi Langsung Manual (Bypass AP Isolation - Tab Kirim)
Pengirim dapat memasukkan `IP:Port`, Kode Ruang 6 karakter pada subnet yang sama, tautan `landrop://`, atau teks JSON QR untuk langsung menghubungkan perangkat.

![Tab input IP dan Kode Ruang AP Isolation](11-ap-isolation-connect-tab.png)

### 7. Pengiriman Teks & Clipboard Instan (AirDrop+)
Dialog kirim teks menyediakan tombol pintas **Tempel dari Clipboard** agar pengguna dapat mengirim catatan, token, atau tautan dalam satu klik.

![Modal kirim teks dan clipboard](10-text-composer-modal.png)

### 8. Indikator Verifikasi Integritas SHA-256
Saat transfer file mencapai 100%, panel menampilkan status `Memverifikasi SHA-256...` sebelum mengonfirmasi file utuh dan menyimpannya ke folder tujuan.

![Status verifikasi SHA-256](12-desktop-verifying-sha256.png)

### 9. Riwayat Transfer Terkelompok
Riwayat lokal dikelompokkan berdasarkan **Hari Ini**, **Kemarin**, dan **Lebih Lama** dengan penanda arah kirim (`↗`) atau terima (`↙`), ukuran file tabular, status verifikasi SHA-256, serta aksi cepat Buka Folder atau Salin Teks.

![Riwayat transfer terkelompok](06-history-grouped-light.png)

### 10. Pengaturan Perangkat & Pilihan Tema (Terang / Gelap / Sistem)
Halaman Pengaturan memuat tombol langsung pemilih tema (`Ikuti Sistem`, `Mode Terang`, `Mode Gelap`), nama perangkat, folder tujuan simpan, kebijakan default konflik file, ukuran chunk streaming, serta identitas sesi TLS ephemeral.

![Pengaturan perangkat dan tema](07-settings-theme-light.png)

### 11. Antarmuka Mobile Android (Mode Terang)
Tata letak responsif untuk layar sempit dengan header bersih, tombol sentuh minimal 44px, kartu perangkat 1 kolom, panel transfer bawah, dan navigasi bawah 3 tab.

![Antarmuka mobile Android mode terang](08-mobile-android-light.png)

### 12. Bottom Sheet Handshake Android & Peringatan Penyimpanan Penuh
Pada perangkat mobile, persetujuan masuk tampil sebagai Bottom Sheet. Jika kapasitas penyimpanan tidak mencukupi ukuran muatan, banner peringatan muncul dan tombol **Terima** dinonaktifkan sebelum transfer dimulai.

![Bottom sheet Android dengan peringatan ruang disk penuh](09-mobile-handshake-dark.png)
