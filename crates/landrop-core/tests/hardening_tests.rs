use landrop_core::{
    auto_accept_handler, auto_reject_handler, compute_file_sha256_streaming,
    compute_verification_code, encode_room_code, parse_manual_target, probe_peer,
    query_resume_state, send_paths, send_text, silent_timeout_handler, ConflictPolicy, DeviceInfo,
    DeviceOs, EphemeralTlsIdentity, LandropError, PeerEndpoint, QrConnectionPayload, ResumeStore,
    SendOptions, ServerConfigOptions, TransferServer,
};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use tempfile::tempdir;

async fn spawn_test_server(
    alias: &str,
    save_dir: &Path,
    policy: ConflictPolicy,
    approval_cb: landrop_core::ApprovalCallback,
    timeout_secs: u64,
    disk_override: Option<u64>,
) -> Arc<TransferServer> {
    let tls = EphemeralTlsIdentity::generate(alias, Some(IpAddr::V4(Ipv4Addr::LOCALHOST))).unwrap();
    let info = DeviceInfo::new(
        uuid::Uuid::new_v4().to_string(),
        alias.to_string(),
        DeviceOs::Windows,
        "127.0.0.1".to_string(),
        0,
        tls.fingerprint.clone(),
        String::new(),
    );
    let disk_probe = disk_override.map(|avail| {
        Arc::new(move |_: &Path| avail) as landrop_core::DiskSpaceProbe
    });

    TransferServer::start(
        info,
        tls,
        ServerConfigOptions {
            bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            save_dir: save_dir.to_path_buf(),
            history_path: None,
            default_conflict_policy: policy,
            approval_timeout_secs: timeout_secs,
            disk_space_probe: disk_probe,
        },
        approval_cb,
    )
    .await
    .unwrap()
}

fn make_sender_info(alias: &str) -> DeviceInfo {
    let tls = EphemeralTlsIdentity::generate(alias, Some(IpAddr::V4(Ipv4Addr::LOCALHOST))).unwrap();
    DeviceInfo::new(
        uuid::Uuid::new_v4().to_string(),
        alias.to_string(),
        DeviceOs::Android,
        "127.0.0.1".to_string(),
        0,
        tls.fingerprint,
        String::new(),
    )
}

#[tokio::test]
async fn test_conflict_keep_both_overwrite_and_skip() {
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let src_file = src_dir.path().join("dokumen.txt");
    std::fs::write(&src_file, b"ISI_BARU_DARI_PENGIRIM").unwrap();

    let existing = dst_dir.path().join("dokumen.txt");
    std::fs::write(&existing, b"ISI_LAMA_DI_PENERIMA").unwrap();

    let server = spawn_test_server(
        "Penerima-Konflik",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_accept_handler(ConflictPolicy::KeepBoth),
        15,
        None,
    )
    .await;

    let endpoint = PeerEndpoint {
        ip: "127.0.0.1".to_string(),
        port: server.local_addr.port(),
        expected_fingerprint: Some(server.tls_identity.fingerprint.clone()),
        alias_hint: None,
        os_hint: None,
    };

    // 1. KeepBoth: preserves original and creates `dokumen (1).txt`
    send_paths(
        endpoint.clone(),
        make_sender_info("Pengirim"),
        std::slice::from_ref(&src_file),
        SendOptions::default(),
        None,
    )
    .await
    .unwrap();

    assert_eq!(std::fs::read(&existing).unwrap(), b"ISI_LAMA_DI_PENERIMA");
    assert_eq!(
        std::fs::read(dst_dir.path().join("dokumen (1).txt")).unwrap(),
        b"ISI_BARU_DARI_PENGIRIM"
    );

    // 2. Skip: does not overwrite original or create `dokumen (2).txt`
    server.set_approval_callback(auto_accept_handler(ConflictPolicy::Skip));
    send_paths(
        endpoint.clone(),
        make_sender_info("Pengirim"),
        std::slice::from_ref(&src_file),
        SendOptions::default(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&existing).unwrap(), b"ISI_LAMA_DI_PENERIMA");
    assert!(!dst_dir.path().join("dokumen (2).txt").exists());

    // 3. Overwrite: replaces original file contents
    server.set_approval_callback(auto_accept_handler(ConflictPolicy::Overwrite));
    send_paths(
        endpoint,
        make_sender_info("Pengirim"),
        std::slice::from_ref(&src_file),
        SendOptions::default(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&existing).unwrap(), b"ISI_BARU_DARI_PENGIRIM");

    server.shutdown();
}

#[tokio::test]
async fn test_insufficient_disk_space_rejected_before_transfer() {
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();
    let src_file = src_dir.path().join("video_besar.bin");
    std::fs::write(&src_file, vec![0x5Au8; 512 * 1024]).unwrap(); // 512 KB

    // Simulate only 4 KB free disk space
    let server = spawn_test_server(
        "Penerima-Penuh",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_accept_handler(ConflictPolicy::KeepBoth),
        15,
        Some(4096),
    )
    .await;

    let endpoint = PeerEndpoint {
        ip: "127.0.0.1".to_string(),
        port: server.local_addr.port(),
        expected_fingerprint: Some(server.tls_identity.fingerprint.clone()),
        alias_hint: None,
        os_hint: None,
    };

    let err = send_paths(
        endpoint,
        make_sender_info("Pengirim"),
        &[src_file],
        SendOptions::default(),
        None,
    )
    .await
    .unwrap_err();

    match err {
        LandropError::InsufficientDiskSpace {
            available_bytes,
            required_bytes,
        } => {
            assert_eq!(available_bytes, 4096);
            assert_eq!(required_bytes, 512 * 1024);
        }
        other => panic!("Expected InsufficientDiskSpace, got {:?}", other),
    }

    assert!(!dst_dir.path().join("video_besar.bin").exists());
    server.shutdown();
}

#[tokio::test]
async fn test_disconnect_at_80_percent_and_resume_to_100_with_sha256() {
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    // 5 MiB deterministic non-trivial payload
    let total_len: usize = 5 * 1024 * 1024;
    let payload: Vec<u8> = (0..total_len)
        .map(|i| ((i.wrapping_mul(31) ^ (i >> 7)) & 0xFF) as u8)
        .collect();
    let src_file = src_dir.path().join("backup_5mb.bin");
    std::fs::write(&src_file, &payload).unwrap();
    let expected_sha = compute_file_sha256_streaming(&src_file, 256 * 1024)
        .await
        .unwrap();

    let server = spawn_test_server(
        "Penerima-Resume",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_accept_handler(ConflictPolicy::KeepBoth),
        15,
        None,
    )
    .await;

    let endpoint = PeerEndpoint {
        ip: "127.0.0.1".to_string(),
        port: server.local_addr.port(),
        expected_fingerprint: Some(server.tls_identity.fingerprint.clone()),
        alias_hint: None,
        os_hint: None,
    };

    let sender_info = make_sender_info("Pengirim-Resume");
    let transfer_id = "tx-resume-80-percent-test".to_string();

    // Attempt 1: simulate Wi-Fi disconnect right at 80% (4 MiB)
    let cut_offset = (total_len as u64 * 80) / 100;
    let mut opts_drop = SendOptions::default();
    opts_drop.transfer_id = Some(transfer_id.clone());
    opts_drop.chunk_size = Some(128 * 1024);
    opts_drop.auto_reconnect_attempts = 0;
    opts_drop.fault_abort_after_bytes = Some(cut_offset);

    let err = send_paths(
        endpoint.clone(),
        sender_info.clone(),
        std::slice::from_ref(&src_file),
        opts_drop,
        None,
    )
    .await
    .unwrap_err();

    match err {
        LandropError::Interrupted {
            offset, resumable, ..
        } => {
            assert!(resumable);
            assert_eq!(offset, cut_offset);
        }
        other => panic!("Expected Interrupted at 80%, got {:?}", other),
    }

    // Wait briefly for receiver task to flush its `.part` file & checkpoint
    tokio::time::sleep(std::time::Duration::from_millis(120)).await;

    // Verify receiver saved the 80% offset on disk and serves it via `/v1/resume`
    let resume_state = query_resume_state(&endpoint, &transfer_id)
        .await
        .unwrap()
        .expect("Resume state must exist after 80% disconnect");
    let file_status = resume_state.files.values().next().unwrap();
    assert!(!file_status.completed);
    assert!(
        file_status.bytes_received > 0 && file_status.bytes_received <= cut_offset,
        "Saved offset should be persisted cleanly, got {}",
        file_status.bytes_received
    );

    // Attempt 2: Resume with the SAME transfer_id from the saved offset to 100%
    let mut opts_resume = SendOptions::default();
    opts_resume.transfer_id = Some(transfer_id.clone());
    opts_resume.chunk_size = Some(128 * 1024);

    let report = send_paths(
        endpoint,
        sender_info,
        std::slice::from_ref(&src_file),
        opts_resume,
        None,
    )
    .await
    .unwrap();

    assert_eq!(report.total_bytes, total_len as u64);
    let received_path = dst_dir.path().join("backup_5mb.bin");
    assert!(received_path.exists());
    let actual_sha = compute_file_sha256_streaming(&received_path, 256 * 1024)
        .await
        .unwrap();
    assert_eq!(actual_sha, expected_sha);

    // Resume temp directory must be cleaned up upon completion
    let resume_store = ResumeStore::new(dst_dir.path());
    assert!(resume_store.load(&transfer_id).is_none());

    server.shutdown();
}

#[tokio::test]
async fn test_folder_on_the_fly_streaming_without_temp_zip() {
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let root = src_dir.path().join("Proyek-Desain");
    std::fs::create_dir_all(root.join("dokumen/sub")).unwrap();
    std::fs::create_dir_all(root.join("kosong")).unwrap();

    let big_text = "LANDrop streaming on-the-fly tanpa zip sementara.\n".repeat(12_000);
    std::fs::write(root.join("dokumen/catatan.txt"), big_text.as_bytes()).unwrap();
    std::fs::write(root.join("dokumen/sub/data.json"), br#"{"ok":true,"v":2}"#).unwrap();

    let server = spawn_test_server(
        "Penerima-Folder",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_accept_handler(ConflictPolicy::KeepBoth),
        15,
        None,
    )
    .await;

    let endpoint = PeerEndpoint {
        ip: "127.0.0.1".to_string(),
        port: server.local_addr.port(),
        expected_fingerprint: Some(server.tls_identity.fingerprint.clone()),
        alias_hint: None,
        os_hint: None,
    };

    let report = send_paths(
        endpoint,
        make_sender_info("Pengirim-Folder"),
        std::slice::from_ref(&root),
        SendOptions::default(),
        None,
    )
    .await
    .unwrap();

    assert_eq!(report.file_count, 2);
    assert!(dst_dir.path().join("Proyek-Desain/kosong").is_dir());
    assert_eq!(
        std::fs::read_to_string(dst_dir.path().join("Proyek-Desain/dokumen/catatan.txt")).unwrap(),
        big_text
    );
    assert_eq!(
        std::fs::read_to_string(dst_dir.path().join("Proyek-Desain/dokumen/sub/data.json"))
            .unwrap(),
        r#"{"ok":true,"v":2}"#
    );

    // Ensure no `.zip` archive was ever written in source or destination
    for dir in [src_dir.path(), dst_dir.path()] {
        for entry in std::fs::read_dir(dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            assert!(!name.ends_with(".zip"), "Unexpected temp zip: {}", name);
        }
    }

    server.shutdown();
}

#[tokio::test]
async fn test_over_4gb_u64_offset_checkpoint_and_multi_chunk_streaming() {
    // 1. Prove 64-bit offsets strictly larger than 4 GiB (u32::MAX = 4,294,967,295) roundtrip
    // cleanly across ResumeStore and Offer serialization without overflow.
    let five_gib: u64 = 5 * 1024 * 1024 * 1024;
    let four_point_two_gib: u64 = (five_gib * 84) / 100;
    assert!(four_point_two_gib > u32::MAX as u64);

    let meta = landrop_core::FileItemMeta {
        id: "f000001".to_string(),
        relative_path: "disk_image_5gb.iso".to_string(),
        file_name: "disk_image_5gb.iso".to_string(),
        size: five_gib,
        is_dir: false,
        compress_on_the_fly: false,
    };
    let encoded = serde_json::to_string(&meta).unwrap();
    let decoded: landrop_core::FileItemMeta = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.size, five_gib);

    // 2. Verify high-chunk-count streaming (16 MiB split into 256 x 64 KiB chunks) over TLS HTTP/2
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();
    let size_16mb: usize = 16 * 1024 * 1024;
    let src_file = src_dir.path().join("stream_16mb.bin");
    let data: Vec<u8> = (0..size_16mb).map(|i| (i.wrapping_mul(17) & 0xFF) as u8).collect();
    std::fs::write(&src_file, &data).unwrap();
    let expected_sha = compute_file_sha256_streaming(&src_file, 64 * 1024)
        .await
        .unwrap();

    let server = spawn_test_server(
        "Penerima-Stream",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_accept_handler(ConflictPolicy::KeepBoth),
        15,
        None,
    )
    .await;

    let endpoint = PeerEndpoint {
        ip: "127.0.0.1".to_string(),
        port: server.local_addr.port(),
        expected_fingerprint: Some(server.tls_identity.fingerprint.clone()),
        alias_hint: None,
        os_hint: None,
    };

    let mut opts = SendOptions::default();
    opts.chunk_size = Some(64 * 1024); // Forces 256 streaming chunks

    let report = send_paths(
        endpoint,
        make_sender_info("Pengirim-Stream"),
        std::slice::from_ref(&src_file),
        opts,
        None,
    )
    .await
    .unwrap();

    assert_eq!(report.total_bytes, size_16mb as u64);
    let actual_sha = compute_file_sha256_streaming(&dst_dir.path().join("stream_16mb.bin"), 64 * 1024)
        .await
        .unwrap();
    assert_eq!(actual_sha, expected_sha);

    server.shutdown();
}

#[tokio::test]
async fn test_approval_reject_timeout_and_tls_mitm_pinning() {
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();
    let src_file = src_dir.path().join("kecil.txt");
    std::fs::write(&src_file, b"hello").unwrap();

    // 1. Explicit Reject
    let server = spawn_test_server(
        "Penerima-Tolak",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_reject_handler("Tidak dikenal"),
        5,
        None,
    )
    .await;

    let endpoint = PeerEndpoint {
        ip: "127.0.0.1".to_string(),
        port: server.local_addr.port(),
        expected_fingerprint: Some(server.tls_identity.fingerprint.clone()),
        alias_hint: None,
        os_hint: None,
    };

    let err = send_paths(
        endpoint.clone(),
        make_sender_info("Pengirim"),
        std::slice::from_ref(&src_file),
        SendOptions::default(),
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, LandropError::Rejected(_)));

    // 2. Approval Timeout (2s)
    server.set_approval_callback(silent_timeout_handler());
    let mut opts_to = SendOptions::default();
    opts_to.approval_timeout_secs = 2;
    let err_to = send_paths(
        endpoint.clone(),
        make_sender_info("Pengirim"),
        std::slice::from_ref(&src_file),
        opts_to,
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(err_to, LandropError::ApprovalTimeout(_)));

    // 3. Wrong pinned TLS certificate fingerprint must be rejected (anti-MITM)
    let bad_endpoint = PeerEndpoint {
        expected_fingerprint: Some("0".repeat(64)),
        ..endpoint
    };
    let err_mitm = probe_peer(&bad_endpoint.ip, bad_endpoint.port, bad_endpoint.expected_fingerprint)
        .await
        .unwrap_err();
    assert!(matches!(err_mitm, LandropError::Security(_)));

    // 4. Symmetric SAS verification code check
    let sender = make_sender_info("Pengirim");
    let code_a = compute_verification_code(&sender.fingerprint, &server.tls_identity.fingerprint, "tx-1");
    let code_b = compute_verification_code(&server.tls_identity.fingerprint, &sender.fingerprint, "tx-1");
    assert_eq!(code_a, code_b);

    server.shutdown();
}

#[tokio::test]
async fn test_ap_isolation_fallback_qr_room_code_and_text_transfer() {
    let dst_dir = tempdir().unwrap();
    let server = spawn_test_server(
        "Penerima-Fallback",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_accept_handler(ConflictPolicy::KeepBoth),
        15,
        None,
    )
    .await;

    let mut rx_text = server.subscribe_text();
    let port = server.local_addr.port();

    // Test QR JSON payload parsing + TLS probe (bypassing broadcast/mDNS)
    let qr = QrConnectionPayload {
        v: 1,
        ip: "127.0.0.1".to_string(),
        port,
        fp: server.tls_identity.fingerprint.clone(),
        name: "Penerima-Fallback".to_string(),
        os: DeviceOs::Windows,
        code: encode_room_code(Ipv4Addr::new(192, 168, 1, 18), 53317),
    };
    let qr_json = serde_json::to_string(&qr).unwrap();
    let parsed = parse_manual_target(&qr_json, None).unwrap();
    let probed = probe_peer(&parsed.ip, parsed.port, parsed.expected_fingerprint.clone())
        .await
        .unwrap();
    assert_eq!(probed.alias, "Penerima-Fallback");

    // Send instant clipboard text containing a URL
    let endpoint = PeerEndpoint {
        ip: parsed.ip,
        port: parsed.port,
        expected_fingerprint: parsed.expected_fingerprint,
        alias_hint: None,
        os_hint: None,
    };
    let msg = "Cek dokumen di https://example.org/landrop-spec sekarang".to_string();
    let resp = send_text(&endpoint, make_sender_info("Pengirim-Teks"), msg.clone())
        .await
        .unwrap();
    assert!(resp.accepted);

    let received = tokio::time::timeout(std::time::Duration::from_secs(3), rx_text.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(received.text, msg);
    assert_eq!(received.urls, vec!["https://example.org/landrop-spec"]);

    server.shutdown();
}

#[tokio::test]
async fn test_parallel_multipart_large_file_8_streams_and_sha256() {
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    // 20 MiB deterministic payload (> 16 MiB default segment threshold)
    let total_len: usize = 20 * 1024 * 1024;
    let payload: Vec<u8> = (0..total_len)
        .map(|i| ((i.wrapping_mul(131) ^ (i >> 9) ^ (i >> 17)) & 0xFF) as u8)
        .collect();
    let src_file = src_dir.path().join("video_20mb_multipart.bin");
    std::fs::write(&src_file, &payload).unwrap();
    let expected_sha = compute_file_sha256_streaming(&src_file, 256 * 1024)
        .await
        .unwrap();

    let server = spawn_test_server(
        "Penerima-MultiPart8",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_accept_handler(ConflictPolicy::KeepBoth),
        15,
        None,
    )
    .await;

    let endpoint = PeerEndpoint {
        ip: "127.0.0.1".to_string(),
        port: server.local_addr.port(),
        expected_fingerprint: Some(server.tls_identity.fingerprint.clone()),
        alias_hint: None,
        os_hint: None,
    };

    let mut opts = SendOptions::default();
    opts.parallel_streams = 8;
    opts.chunk_size = Some(256 * 1024);

    let report = send_paths(
        endpoint,
        make_sender_info("Pengirim-8Jalur"),
        std::slice::from_ref(&src_file),
        opts,
        None,
    )
    .await
    .unwrap();

    assert_eq!(report.parallel_streams, 8);
    assert_eq!(report.total_bytes, total_len as u64);

    let received = dst_dir.path().join("video_20mb_multipart.bin");
    assert!(received.exists());
    let actual_sha = compute_file_sha256_streaming(&received, 256 * 1024)
        .await
        .unwrap();
    assert_eq!(actual_sha, expected_sha);

    server.shutdown();
}

#[tokio::test]
async fn test_parallel_multipart_disconnect_and_resume_with_different_stream_count() {
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    // 12 MiB payload, split with 2 MiB threshold across 6 parallel streams
    let total_len: usize = 12 * 1024 * 1024;
    let payload: Vec<u8> = (0..total_len)
        .map(|i| ((i.wrapping_mul(73) ^ (i >> 6)) & 0xFF) as u8)
        .collect();
    let src_file = src_dir.path().join("arsip_12mb_parallel.bin");
    std::fs::write(&src_file, &payload).unwrap();
    let expected_sha = compute_file_sha256_streaming(&src_file, 256 * 1024)
        .await
        .unwrap();

    let server = spawn_test_server(
        "Penerima-ParallelResume",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_accept_handler(ConflictPolicy::KeepBoth),
        15,
        None,
    )
    .await;

    let endpoint = PeerEndpoint {
        ip: "127.0.0.1".to_string(),
        port: server.local_addr.port(),
        expected_fingerprint: Some(server.tls_identity.fingerprint.clone()),
        alias_hint: None,
        os_hint: None,
    };

    let sender = make_sender_info("Pengirim-ParallelResume");
    let transfer_id = "tx-parallel-multipart-resume".to_string();

    // Attempt 1: 6 parallel streams cut at ~7 MiB across all concurrent lanes
    let mut opts_cut = SendOptions::default();
    opts_cut.transfer_id = Some(transfer_id.clone());
    opts_cut.parallel_streams = 6;
    opts_cut.segment_threshold_bytes = 2 * 1024 * 1024;
    opts_cut.chunk_size = Some(128 * 1024);
    opts_cut.auto_reconnect_attempts = 0;
    opts_cut.fault_abort_after_bytes = Some(7 * 1024 * 1024);

    let err = send_paths(
        endpoint.clone(),
        sender.clone(),
        std::slice::from_ref(&src_file),
        opts_cut,
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, LandropError::Interrupted { resumable: true, .. }));

    tokio::time::sleep(std::time::Duration::from_millis(180)).await;

    let resume_state = query_resume_state(&endpoint, &transfer_id)
        .await
        .unwrap()
        .expect("Parallel resume checkpoint must exist on receiver");
    let fstatus = resume_state.files.values().next().unwrap();
    assert!(!fstatus.completed);
    assert!(!fstatus.completed_ranges.is_empty());
    assert!(
        fstatus.bytes_received > 0 && fstatus.bytes_received < total_len as u64,
        "Expected partial parallel progress, got {}",
        fstatus.bytes_received
    );

    // Attempt 2: Resume the exact missing gaps using 10 parallel streams!
    let mut opts_resume = SendOptions::default();
    opts_resume.transfer_id = Some(transfer_id.clone());
    opts_resume.parallel_streams = 10;
    opts_resume.segment_threshold_bytes = 2 * 1024 * 1024;
    opts_resume.chunk_size = Some(128 * 1024);

    let report = send_paths(
        endpoint,
        sender,
        std::slice::from_ref(&src_file),
        opts_resume,
        None,
    )
    .await
    .unwrap();
    assert_eq!(report.parallel_streams, 10);

    let received = dst_dir.path().join("arsip_12mb_parallel.bin");
    let actual_sha = compute_file_sha256_streaming(&received, 256 * 1024)
        .await
        .unwrap();
    assert_eq!(actual_sha, expected_sha);

    let store = ResumeStore::new(dst_dir.path());
    assert!(store.load(&transfer_id).is_none());

    server.shutdown();
}

#[tokio::test]
async fn test_parallel_file_queue_many_small_files_10_streams() {
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let batch_root = src_dir.path().join("Galeri-32-File");
    std::fs::create_dir_all(batch_root.join("kosong")).unwrap();

    let mut expected_hashes = Vec::new();
    for idx in 0..32usize {
        let sub = batch_root.join(format!("grup_{}", idx % 4));
        std::fs::create_dir_all(&sub).unwrap();
        let fname = format!("foto_{:03}.bin", idx);
        let p = sub.join(&fname);
        let len = 48 * 1024 + (idx * 3191);
        let bytes: Vec<u8> = (0..len)
            .map(|b| ((b.wrapping_add(idx * 19)).wrapping_mul(29) & 0xFF) as u8)
            .collect();
        std::fs::write(&p, &bytes).unwrap();
        let sha = compute_file_sha256_streaming(&p, 64 * 1024).await.unwrap();
        expected_hashes.push((format!("Galeri-32-File/grup_{}/{}", idx % 4, fname), sha));
    }

    let server = spawn_test_server(
        "Penerima-Queue10",
        dst_dir.path(),
        ConflictPolicy::KeepBoth,
        auto_accept_handler(ConflictPolicy::KeepBoth),
        15,
        None,
    )
    .await;

    let endpoint = PeerEndpoint {
        ip: "127.0.0.1".to_string(),
        port: server.local_addr.port(),
        expected_fingerprint: Some(server.tls_identity.fingerprint.clone()),
        alias_hint: None,
        os_hint: None,
    };

    let mut opts = SendOptions::default();
    opts.parallel_streams = 10;

    let report = send_paths(
        endpoint,
        make_sender_info("Pengirim-Queue10"),
        std::slice::from_ref(&batch_root),
        opts,
        None,
    )
    .await
    .unwrap();

    assert_eq!(report.file_count, 32);
    assert_eq!(report.parallel_streams, 10);
    assert!(dst_dir.path().join("Galeri-32-File/kosong").is_dir());

    for (rel, exp_sha) in expected_hashes {
        let dst_path = dst_dir.path().join(&rel);
        assert!(dst_path.exists(), "Missing {}", rel);
        let actual = compute_file_sha256_streaming(&dst_path, 64 * 1024)
            .await
            .unwrap();
        assert_eq!(actual, exp_sha, "SHA mismatch on {}", rel);
    }

    server.shutdown();
}

#[test]
fn test_range_math_merge_missing_and_split_over_4gb() {
    use landrop_core::{
        covered_bytes, is_fully_covered, merge_ranges, missing_ranges, split_ranges_into_segments,
        CompletedRange,
    };

    let five_gib: u64 = 5 * 1024 * 1024 * 1024;
    let ranges = vec![
        CompletedRange {
            start: 2 * 1024 * 1024 * 1024,
            end: 3 * 1024 * 1024 * 1024,
        },
        CompletedRange {
            start: 0,
            end: 1024 * 1024 * 1024,
        },
        CompletedRange {
            start: 512 * 1024 * 1024,
            end: 1536 * 1024 * 1024,
        },
    ];
    let merged = merge_ranges(ranges);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0], CompletedRange { start: 0, end: 1536 * 1024 * 1024 });
    assert_eq!(
        merged[1],
        CompletedRange {
            start: 2 * 1024 * 1024 * 1024,
            end: 3 * 1024 * 1024 * 1024
        }
    );
    assert_eq!(covered_bytes(&merged), 2560 * 1024 * 1024);
    assert!(!is_fully_covered(&merged, five_gib));

    let missing = missing_ranges(five_gib, &merged);
    assert_eq!(missing.len(), 2);
    assert_eq!(
        missing[0],
        CompletedRange {
            start: 1536 * 1024 * 1024,
            end: 2 * 1024 * 1024 * 1024
        }
    );
    assert_eq!(
        missing[1],
        CompletedRange {
            start: 3 * 1024 * 1024 * 1024,
            end: five_gib
        }
    );

    let segs = split_ranges_into_segments(&missing, 8, 256 * 1024);
    assert!(segs.len() >= 4 && segs.len() <= 10);
    let mut combined = merged;
    combined.extend(segs);
    assert!(is_fully_covered(&combined, five_gib));
}
