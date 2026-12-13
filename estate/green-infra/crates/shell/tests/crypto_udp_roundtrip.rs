use boundary::{
    BufHandle, BufPool, CipherTask, CoreOutput, DecryptedRx, EcnCodepoint, KeyTableUpdate,
};
use core::net::{IpAddr, Ipv6Addr, SocketAddr};
use green_core::CoreEngine;
use green_core::aspects::MetricsAspect;
use green_core::inner_ip::InnerTuple;
use green_core::sanstun::PeerConfig;
use green_core::sanstun::handshake::REKEY_AFTER_NS;
use shell::crypto::{
    CryptoDispatchMode, PARALLEL_CRYPTO_MIN_BYTES, PARALLEL_CRYPTO_THRESHOLD, decrypt_rx_batch,
    dispatch_mode_for_batch, encrypt_tx_batch,
};
use shell::key_store::KeyStore;

fn peer_cfg(peer_id: u32) -> PeerConfig {
    let ip = Ipv6Addr::new(0xfd10, 0x100, 0, 0, 0, 0, 0, peer_id as u16);
    PeerConfig {
        peer_id,
        endpoint: SocketAddr::new(IpAddr::V6(ip), 51820),
        inner_tuple: InnerTuple {
            src_ip: ip.octets(),
            dst_ip: Ipv6Addr::new(0xfd10, 0x100, 0, 0, 0, 0, 0, 1).octets(),
            src_port: 4000,
            dst_port: 4433,
        },
        psk: [0x24; 32],
        remote_pub: [0x42; 32],
    }
}

fn empty_task() -> CipherTask {
    CipherTask {
        handle: BufHandle(0),
        total_len: 0,
        gso_size: 0,
        key_id: 0,
        start_nonce: 0,
        ecn: EcnCodepoint::NotEct,
        peer_addr: SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 51820),
    }
}

fn empty_rx() -> DecryptedRx {
    DecryptedRx {
        handle: BufHandle(0),
        payload_len: 0,
        peer_id: 0,
        nonce: 0,
        ecn: EcnCodepoint::NotEct,
    }
}

#[test]
fn adaptive_crypto_inline_and_rayon_gso_round_trip_with_tamper_drop() {
    let mut engine = CoreEngine::new_with_aspect(MetricsAspect::default(), 1360, [1u8; 32], 0);
    let mut pool = BufPool::new(64, 8);
    let keys = KeyStore::new();

    let mut tx_tasks = [empty_task(); 32];
    let mut key_updates = [KeyTableUpdate::Evict { receiver_index: 0 }; 8];
    {
        let mut init_out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        engine
            .add_peer_established(peer_cfg(7), 0, &mut init_out)
            .unwrap();
        keys.apply_updates(init_out.key_updates_slice());
    }

    // 1. Small single-packet batch uses Inline dispatch and round-trips through decrypt.
    engine
        .enqueue_outbound(7, &[0xAA; 100], EcnCodepoint::Ect0)
        .unwrap();
    let mut out1 = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(1_000_000, &[], &mut pool, &mut out1);
    assert_eq!(out1.tx_written, 1);
    assert_eq!(out1.tx_slice()[0].gso_size, 0);

    let enc_stats_inline = encrypt_tx_batch(out1.tx_slice(), &mut pool, &keys);
    assert_eq!(enc_stats_inline.mode, Some(CryptoDispatchMode::Inline));
    assert_eq!(enc_stats_inline.segments_encrypted, 1);

    let mut rx_out = [empty_rx(); 64];
    let raw_inline = [(
        tx_tasks[0].handle,
        tx_tasks[0].total_len as u16,
        tx_tasks[0].ecn,
    )];
    let dec_inline = decrypt_rx_batch(&raw_inline, &mut pool, &keys, &mut rx_out);
    assert_eq!(dec_inline.mode, Some(CryptoDispatchMode::Inline));
    assert_eq!(dec_inline.packets_accepted, 1);
    assert_eq!(dec_inline.packets_dropped, 0);

    let mut out_rx = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(2_000_000, &rx_out[..1], &mut pool, &mut out_rx);
    assert!(pool.free(rx_out[0].handle));
    assert_eq!(engine.aspect.rx_accepted, 1);
    assert_eq!(pool.in_use_count(), 0);

    // 2. Medium 12-segment GSO burst stays cache-hot Inline (below PARALLEL_CRYPTO_THRESHOLD).
    let med_burst = [0xBBu8; 12 * 1280];
    engine
        .enqueue_outbound(7, &med_burst, EcnCodepoint::Ect0)
        .unwrap();
    let mut out_med = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(2_500_000, &[], &mut pool, &mut out_med);
    assert_eq!(out_med.tx_written, 1);
    let med_task = out_med.tx_slice()[0];
    assert!(med_task.gso_size > 0);

    let enc_med = encrypt_tx_batch(&[med_task], &mut pool, &keys);
    assert_eq!(enc_med.mode, Some(CryptoDispatchMode::Inline));
    assert_eq!(enc_med.segments_encrypted, 12);

    let med_stride = med_task.gso_size as usize;
    let mut raw_med = Vec::with_capacity(12);
    for i in 0..12 {
        let h = pool.alloc_single().unwrap();
        let start = i * med_stride;
        let seg = pool.slice(med_task.handle)[start..start + med_stride].to_vec();
        pool.slice_mut(h)[..med_stride].copy_from_slice(&seg);
        raw_med.push((h, med_stride as u16, EcnCodepoint::Ect0));
    }
    assert!(pool.free(med_task.handle));

    let dec_med = decrypt_rx_batch(&raw_med, &mut pool, &keys, &mut rx_out);
    assert_eq!(dec_med.mode, Some(CryptoDispatchMode::Inline));
    assert_eq!(dec_med.packets_accepted, 12);
    assert_eq!(dec_med.packets_dropped, 0);

    let mut out_rx_med = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(2_800_000, &rx_out[..12], &mut pool, &mut out_rx_med);
    for rx in &rx_out[..12] {
        assert!(pool.free(rx.handle));
    }
    assert_eq!(engine.aspect.rx_accepted, 13);
    assert_eq!(pool.in_use_count(), 0);

    // 3. Large 48-segment GSO super-buffer (>= 48 segs & >= 48 KiB) uses Rayon on encrypt & decrypt.
    let half_burst = [0xCDu8; 24 * 1280];
    engine
        .enqueue_outbound(7, &half_burst, EcnCodepoint::Ect1)
        .unwrap();
    let mut out_a = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(3_000_000, &[], &mut pool, &mut out_a);
    assert_eq!(out_a.tx_written, 1);
    let mut gso_task = out_a.tx_slice()[0];

    engine
        .enqueue_outbound(7, &half_burst, EcnCodepoint::Ect1)
        .unwrap();
    let mut out_b = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(3_100_000, &[], &mut pool, &mut out_b);
    assert_eq!(out_b.tx_written, 1);
    let gso_b = out_b.tx_slice()[0];

    assert_eq!(gso_task.gso_size, gso_b.gso_size);
    assert_eq!(gso_task.start_nonce + 24, gso_b.start_nonce);
    let half_len = gso_task.total_len as usize;
    let second_half = pool.slice(gso_b.handle)[..half_len].to_vec();
    pool.slice_mut(gso_task.handle)[half_len..half_len * 2].copy_from_slice(&second_half);
    assert!(pool.free(gso_b.handle));
    gso_task.total_len *= 2;

    let stride = gso_task.gso_size as usize;
    let total_segs = gso_task.total_len as usize / stride;
    assert_eq!(total_segs, PARALLEL_CRYPTO_THRESHOLD);
    assert!(gso_task.total_len as usize >= PARALLEL_CRYPTO_MIN_BYTES);

    let enc_gso = encrypt_tx_batch(&[gso_task], &mut pool, &keys);
    assert_eq!(enc_gso.mode, Some(CryptoDispatchMode::Rayon));
    assert_eq!(enc_gso.segments_encrypted, 48);

    // Copy all 48 segments to single handles and tamper segment 5 -> MUST drop & free in shell!
    let mut raw_segs = Vec::with_capacity(48);
    for i in 0..48 {
        let h = pool.alloc_single().unwrap();
        let start = i * stride;
        let seg = pool.slice(gso_task.handle)[start..start + stride].to_vec();
        pool.slice_mut(h)[..stride].copy_from_slice(&seg);
        if i == 5 {
            pool.slice_mut(h)[stride - 1] ^= 0xFF;
        }
        raw_segs.push((h, stride as u16, EcnCodepoint::Ect1));
    }
    assert!(pool.free(gso_task.handle));

    let dec_rayon = decrypt_rx_batch(&raw_segs, &mut pool, &keys, &mut rx_out);
    assert_eq!(dec_rayon.mode, Some(CryptoDispatchMode::Rayon));
    assert_eq!(dec_rayon.packets_accepted, 47);
    assert_eq!(dec_rayon.packets_dropped, 1);

    let mut out_rx2 = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(4_000_000, &rx_out[..47], &mut pool, &mut out_rx2);
    for rx in &rx_out[..47] {
        assert!(pool.free(rx.handle));
    }
    assert_eq!(engine.aspect.rx_accepted, 60);
    assert_eq!(pool.in_use_count(), 0, "all handles must be recycled");

    // 4. Byte-threshold gate keeps 48 tiny packets inline even when count >= threshold.
    assert_eq!(
        dispatch_mode_for_batch(PARALLEL_CRYPTO_THRESHOLD, PARALLEL_CRYPTO_THRESHOLD * 256),
        CryptoDispatchMode::Inline
    );

    // 5. Rekey swaps ArcSwap<KeyTable> cleanly and drops stale/evicted keys.
    let mut out_rekey = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(REKEY_AFTER_NS + 5_000_000, &[], &mut pool, &mut out_rekey);
    assert_eq!(out_rekey.key_updates_written, 1);
    keys.apply_updates(out_rekey.key_updates_slice());
}
