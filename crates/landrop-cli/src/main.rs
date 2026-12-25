use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use landrop_core::{
    auto_accept_handler, clamp_parallel_streams, default_device_alias, default_download_dir,
    detect_local_ipv4, encode_room_code, parse_manual_target, send_paths, send_text,
    ApprovalCallback, ConflictPolicy, DeviceInfo, DeviceOs, DiscoveryService,
    EphemeralTlsIdentity, PeerEndpoint, SendOptions, ServerConfigOptions, TransferPhase,
    TransferProgressEvent, TransferServer, UserApprovalDecision, DEFAULT_PARALLEL_STREAMS,
    DEFAULT_SEGMENT_THRESHOLD_BYTES, DEFAULT_TRANSFER_PORT,
};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Parser)]
#[command(
    name = "landrop",
    about = "LANDrop CLI: Transfer file, folder, dan teks LAN-first terenkripsi TLS dengan streaming chunk dan resume."
)]
struct Cli {
    /// Nama perangkat yang terlihat di jaringan lokal
    #[arg(long)]
    name: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Copy, Clone, ValueEnum)]
enum CliConflict {
    KeepBoth,
    Overwrite,
    Skip,
}

impl From<CliConflict> for ConflictPolicy {
    fn from(value: CliConflict) -> Self {
        match value {
            CliConflict::KeepBoth => ConflictPolicy::KeepBoth,
            CliConflict::Overwrite => ConflictPolicy::Overwrite,
            CliConflict::Skip => ConflictPolicy::Skip,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Jalankan penerima file/folder/teks di jaringan lokal (auto-discovery + TLS)
    Receive {
        /// Port TCP/TLS (default 53317)
        #[arg(short, long, default_value_t = DEFAULT_TRANSFER_PORT)]
        port: u16,
        /// Folder tujuan penyimpanan
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Terima otomatis tanpa prompt interaktif
        #[arg(long)]
        auto_accept: bool,
        /// Kebijakan bentrok nama file
        #[arg(long, value_enum, default_value_t = CliConflict::KeepBoth)]
        conflict: CliConflict,
        /// Batas waktu persetujuan (detik)
        #[arg(long, default_value_t = 30)]
        timeout: u64,
    },
    /// Kirim satu atau lebih file/folder ke perangkat tujuan (IP:Port, kode ruang, atau data QR)
    Send {
        /// Target peer: IP:Port, kode ruang 6 karakter, atau payload QR
        target: String,
        /// Daftar path file atau folder yang akan dikirim
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Ukuran chunk dalam KB (64..=1024)
        #[arg(long)]
        chunk_kb: Option<usize>,
        /// Jumlah jalur paralel (1..=16) untuk multi-part file besar & paralel file kecil
        #[arg(short = 's', long, default_value_t = DEFAULT_PARALLEL_STREAMS)]
        streams: usize,
        /// Transfer ID untuk melanjutkan sesi yang sempat terputus (resume)
        #[arg(long)]
        transfer_id: Option<String>,
        /// Batas waktu persetujuan penerima (detik)
        #[arg(long, default_value_t = 30)]
        timeout: u64,
    },
    /// Kirim teks / clipboard instan ke perangkat tujuan
    SendText {
        /// Target peer: IP:Port, kode ruang 6 karakter, atau payload QR
        target: String,
        /// Pesan teks yang akan dikirim
        text: String,
    },
    /// Pindai perangkat LANDrop aktif di jaringan Wi-Fi lokal (mDNS + UDP)
    Peers {
        /// Lama pemindaian dalam detik
        #[arg(short, long, default_value_t = 4)]
        seconds: u64,
    },
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

fn format_eta(secs: Option<u64>) -> String {
    match secs {
        Some(s) => format!("{:02}:{:02}", s / 60, s % 60),
        None => "--:--".to_string(),
    }
}

fn print_progress(evt: &TransferProgressEvent) {
    let mb_s = evt.speed_bytes_per_sec / (1024.0 * 1024.0);
    match evt.phase {
        TransferPhase::PendingApproval => {
            eprintln!(
                "[Menunggu Persetujuan] {} | Kode Verifikasi TLS: {}",
                evt.peer_name,
                evt.verification_code.as_deref().unwrap_or("-")
            );
        }
        TransferPhase::Transferring => {
            let stream_tag = if evt.parallel_streams > 1 {
                format!(" | {} jalur", evt.parallel_streams)
            } else {
                String::new()
            };
            eprint!(
                "\r[{:5.1}%] {:.2} MB/s | Sisa {} | {} / {}{}   ",
                evt.percent,
                mb_s,
                format_eta(evt.eta_seconds),
                format_bytes(evt.bytes_transferred),
                format_bytes(evt.total_bytes),
                stream_tag,
            );
            let _ = io::stderr().flush();
        }
        TransferPhase::VerifyingSha256 => {
            eprintln!("\n[Memverifikasi SHA-256...] {}", evt.current_file.as_deref().unwrap_or(""));
        }
        TransferPhase::PausedDisconnected => {
            eprintln!(
                "\n[Koneksi Terputus di {:.1}%] Offset tersimpan ({} / {}). Gunakan --transfer-id {} untuk melanjutkan.",
                evt.percent,
                format_bytes(evt.bytes_transferred),
                format_bytes(evt.total_bytes),
                evt.transfer_id
            );
        }
        TransferPhase::Reconnecting => {
            eprintln!("\n[Mencoba menyambung ulang...]");
        }
        TransferPhase::Completed => {
            eprintln!(
                "\n[Terverifikasi SHA-256] Selesai ({}) -> {}",
                format_bytes(evt.total_bytes),
                evt.title
            );
        }
        TransferPhase::Cancelled => {
            eprintln!("\n[Dibatalkan] {}", evt.title);
        }
        TransferPhase::Failed => {
            eprintln!(
                "\n[Gagal] {}",
                evt.error_message.as_deref().unwrap_or("Terjadi kesalahan")
            );
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let cli = Cli::parse();
    let alias = cli.name.unwrap_or_else(default_device_alias);
    let local_ip = detect_local_ipv4().unwrap_or(Ipv4Addr::LOCALHOST);
    let tls_identity = EphemeralTlsIdentity::generate(&alias, Some(IpAddr::V4(local_ip)))?;
    let device_id = uuid::Uuid::new_v4().to_string();

    match cli.command {
        Commands::Receive {
            port,
            out,
            auto_accept,
            conflict,
            timeout,
        } => {
            let save_dir = out.unwrap_or_else(default_download_dir);
            let policy: ConflictPolicy = conflict.into();
            let room_code = encode_room_code(local_ip, port);
            let local_info = DeviceInfo::new(
                device_id,
                alias.clone(),
                DeviceOs::current(),
                local_ip.to_string(),
                port,
                tls_identity.fingerprint.clone(),
                room_code.clone(),
            );

            let approval_cb: ApprovalCallback = if auto_accept {
                auto_accept_handler(policy)
            } else {
                Arc::new(move |evt, reply| {
                    eprintln!("\n=== Permintaan Masuk (TLS) ===");
                    eprintln!(
                        "Pengirim : {} ({}) [{}]",
                        evt.offer.sender.alias,
                        evt.offer.sender.os.label(),
                        evt.offer.sender.ip
                    );
                    eprintln!("Kode TLS : {}", evt.verification_code);
                    eprintln!(
                        "Muatan   : {} file, {} folder ({})",
                        evt.offer.file_count,
                        evt.offer.folder_count,
                        format_bytes(evt.offer.total_size)
                    );
                    if evt.insufficient_space {
                        eprintln!(
                            "PERINGATAN: Ruang disk tersisa {} (dibutuhkan {}). Otomatis ditolak.",
                            format_bytes(evt.available_disk_bytes),
                            format_bytes(evt.offer.total_size)
                        );
                        let _ = reply.send(UserApprovalDecision::reject("Ruang penyimpanan penuh"));
                        return;
                    }
                    if !evt.conflicting_files.is_empty() {
                        eprintln!(
                            "Konflik  : {} file sudah ada (kebijakan aktif: {:?})",
                            evt.conflicting_files.len(),
                            policy
                        );
                    }
                    eprint!("Terima transfer ini? [Y/n]: ");
                    let _ = io::stderr().flush();
                    std::thread::spawn(move || {
                        let mut line = String::new();
                        if io::stdin().read_line(&mut line).is_ok() {
                            let ans = line.trim().to_ascii_lowercase();
                            if ans.is_empty() || ans == "y" || ans == "ya" {
                                let _ = reply.send(UserApprovalDecision::accept(policy));
                            } else {
                                let _ = reply.send(UserApprovalDecision::reject("Ditolak pengguna"));
                            }
                        }
                    });
                })
            };

            let server = TransferServer::start(
                local_info.clone(),
                tls_identity,
                ServerConfigOptions {
                    bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port),
                    save_dir: save_dir.clone(),
                    history_path: None,
                    default_conflict_policy: policy,
                    approval_timeout_secs: timeout,
                    disk_space_probe: None,
                },
                approval_cb,
            )
            .await
            .context("Gagal menjalankan server penerima LANDrop")?;

            let actual_port = server.local_addr.port();
            let actual_room = encode_room_code(local_ip, actual_port);
            let mut disc_info = server.local_info();
            disc_info.room_code = actual_room.clone();
            let discovery = DiscoveryService::start(disc_info, None)?;

            println!("LANDrop aktif dan siap menerima (TLS HTTP/2)");
            println!("  Perangkat  : {} ({})", alias, DeviceOs::current().label());
            println!("  Alamat     : {}:{}", local_ip, actual_port);
            println!("  Kode Ruang : {}", actual_room);
            println!("  Simpan ke  : {}", save_dir.display());
            println!("  Tekan Ctrl+C untuk berhenti.\n");

            let mut rx_prog = server.subscribe_progress();
            let mut rx_text = server.subscribe_text();

            let prog_task = tokio::spawn(async move {
                while let Ok(evt) = rx_prog.recv().await {
                    print_progress(&evt);
                }
            });

            let text_task = tokio::spawn(async move {
                while let Ok(evt) = rx_text.recv().await {
                    println!(
                        "\n[Teks Masuk dari {} ({})]\n{}\n",
                        evt.sender_name, evt.sender_ip, evt.text
                    );
                }
            });

            tokio::signal::ctrl_c().await?;
            println!("\nMenghentikan LANDrop...");
            discovery.shutdown();
            server.shutdown();
            prog_task.abort();
            text_task.abort();
        }
        Commands::Send {
            target,
            paths,
            chunk_kb,
            streams,
            transfer_id,
            timeout,
        } => {
            let resolved = parse_manual_target(&target, Some(local_ip))?;
            let local_info = DeviceInfo::new(
                device_id,
                alias,
                DeviceOs::current(),
                local_ip.to_string(),
                0,
                tls_identity.fingerprint.clone(),
                String::new(),
            );

            let cancel = CancellationToken::new();
            let cancel_sig = cancel.clone();
            tokio::spawn(async move {
                if tokio::signal::ctrl_c().await.is_ok() {
                    cancel_sig.cancel();
                }
            });

            let endpoint = PeerEndpoint {
                ip: resolved.ip,
                port: resolved.port,
                expected_fingerprint: resolved.expected_fingerprint,
                alias_hint: resolved.alias_hint,
                os_hint: None,
            };

            let options = SendOptions {
                transfer_id,
                chunk_size: chunk_kb.map(|k| k * 1024),
                parallel_streams: clamp_parallel_streams(streams),
                segment_threshold_bytes: DEFAULT_SEGMENT_THRESHOLD_BYTES,
                approval_timeout_secs: timeout,
                auto_reconnect_attempts: 2,
                cancel,
                fault_abort_after_bytes: None,
            };

            let report = send_paths(
                endpoint,
                local_info,
                &paths,
                options,
                Some(Arc::new(|evt| print_progress(&evt))),
            )
            .await?;

            println!(
                "Transfer selesai: {} file ({}, {} jalur paralel), Transfer ID: {}, Kode Verifikasi: {}",
                report.file_count,
                format_bytes(report.total_bytes),
                report.parallel_streams,
                report.transfer_id,
                report.verification_code
            );
        }
        Commands::SendText { target, text } => {
            let resolved = parse_manual_target(&target, Some(local_ip))?;
            let local_info = DeviceInfo::new(
                device_id,
                alias,
                DeviceOs::current(),
                local_ip.to_string(),
                0,
                tls_identity.fingerprint.clone(),
                String::new(),
            );
            let endpoint = PeerEndpoint {
                ip: resolved.ip,
                port: resolved.port,
                expected_fingerprint: resolved.expected_fingerprint,
                alias_hint: resolved.alias_hint,
                os_hint: None,
            };
            let resp = send_text(&endpoint, local_info, text).await?;
            println!("Teks terkirim (ID: {})", resp.received_id);
        }
        Commands::Peers { seconds } => {
            let local_info = DeviceInfo::new(
                device_id,
                alias,
                DeviceOs::current(),
                local_ip.to_string(),
                DEFAULT_TRANSFER_PORT,
                tls_identity.fingerprint.clone(),
                encode_room_code(local_ip, DEFAULT_TRANSFER_PORT),
            );
            let discovery = DiscoveryService::start(local_info, None)?;
            println!("Memindai perangkat LANDrop selama {} detik...", seconds);
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            let peers = discovery.peers();
            discovery.shutdown();
            if peers.is_empty() {
                println!("Belum ada perangkat lain yang terdeteksi di jaringan lokal.");
            } else {
                for p in peers {
                    println!(
                        "- {} ({}) | {}:{} [{}] | Kode: {} | via {}",
                        p.alias,
                        p.os.label(),
                        p.ip,
                        p.port,
                        p.ip_short,
                        p.room_code,
                        p.source
                    );
                }
            }
        }
    }

    Ok(())
}
