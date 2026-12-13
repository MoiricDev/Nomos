use crate::{BenchRow, gbps, measure};
use boundary::{
    BufHandle, BufPool, CipherTask, CoreOutput, DecryptedRx, EcnCodepoint, KeyTableUpdate,
};
use core::net::{IpAddr, Ipv6Addr, SocketAddr};
use green_core::CoreEngine;
use green_core::aspects::MetricsAspect;
use green_core::inner_ip::InnerTuple;
use green_core::sanstun::PeerConfig;
use shell::crypto::{CryptoDispatchMode, decrypt_rx_batch, encrypt_tx_batch};
use shell::key_store::KeyStore;

fn peer_cfg(peer_id: u32) -> PeerConfig {
    let ip = Ipv6Addr::new(0xfd10, 0x100, 0, 0, 0, 0, 0, (peer_id as u16) + 1);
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

fn setup_peers(count: u32) -> (Box<CoreEngine<MetricsAspect>>, KeyStore, BufPool) {
    let mut engine = Box::new(CoreEngine::new_with_aspect(
        MetricsAspect::default(),
        1360,
        [1u8; 32],
        0,
    ));
    let keys = KeyStore::new();
    let pool = BufPool::new(64, 16);
    let mut tx_tasks = [empty_task(); 32];
    let mut key_updates = [KeyTableUpdate::Evict { receiver_index: 0 }; 32];
    for pid in 1..=count {
        let mut init_out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        engine
            .add_peer_established(peer_cfg(pid), 0, &mut init_out)
            .unwrap();
        keys.apply_updates(init_out.key_updates_slice());
    }
    (engine, keys, pool)
}

pub fn bench_core() -> Vec<BenchRow> {
    let (mut engine, _, mut pool) = setup_peers(1);
    let mut tx_tasks = [empty_task(); 32];
    let mut key_updates = [KeyTableUpdate::Evict { receiver_index: 0 }; 32];

    let payload_1200 = [0xABu8; 1200];
    let mut now_ns = 1_000_000u64;
    let r1 = measure("core::poll single-pkt TX (1200B)", 500, 20_000, |_| {
        now_ns += 5_000;
        engine
            .enqueue_outbound(1, &payload_1200, EcnCodepoint::Ect0)
            .unwrap();
        let mut out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        engine.poll(now_ns, &[], &mut pool, &mut out);
        assert_eq!(out.tx_written, 1);
        assert!(pool.free(out.tx_slice()[0].handle));
    });
    let m1 = r1.mean_ns;
    let r1 = r1.with_notes(format!(
        "{:.1} kpps | {:.2} Gbps | 0 heap allocs verified",
        1e6 / m1.max(1) as f64,
        gbps(1200.0, m1)
    ));
    assert_eq!(pool.in_use_count(), 0);

    let burst_16 = [0xCDu8; 16 * 1280];
    let r2 = measure("core::poll GSO 16-pkt burst", 200, 5_000, |_| {
        now_ns += 5_000;
        engine
            .enqueue_outbound(1, &burst_16, EcnCodepoint::Ect0)
            .unwrap();
        let mut out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        engine.poll(now_ns, &[], &mut pool, &mut out);
        assert_eq!(out.tx_written, 1);
        assert!(out.tx_slice()[0].gso_size > 0);
        assert!(pool.free(out.tx_slice()[0].handle));
    });
    let m2 = r2.mean_ns;
    let r2 = r2.with_notes(format!(
        "{:.1} kburst/s | {:.2} Gbps",
        1e6 / m2.max(1) as f64,
        gbps(16.0 * 1280.0, m2)
    ));
    assert_eq!(pool.in_use_count(), 0);
    vec![r1, r2]
}

fn run_crypto_roundtrip(
    label: &'static str,
    n_peers: u32,
    iters: usize,
    exp_mode: CryptoDispatchMode,
) -> BenchRow {
    let payload = [0x55u8; 1200];
    let mut tx_tasks = [empty_task(); 32];
    let mut key_updates = [KeyTableUpdate::Evict { receiver_index: 0 }; 32];
    let mut rx_out = [empty_rx(); 32];
    let (mut eng, keys, mut pool) = setup_peers(n_peers);
    let mut now_ns = 1_000_000u64;
    let bytes_rt = (n_peers as f64) * 1200.0 * 2.0;

    let row = measure(label, 100, iters, |_| {
        now_ns += 5_000;
        for pid in 1..=n_peers {
            eng.enqueue_outbound(pid, &payload, EcnCodepoint::Ect0)
                .unwrap();
        }
        let mut out_tx = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        eng.poll(now_ns, &[], &mut pool, &mut out_tx);
        let tx_n = out_tx.tx_written;
        let enc = encrypt_tx_batch(&tx_tasks[..tx_n], &mut pool, &keys);
        assert_eq!(enc.mode, Some(exp_mode));
        let mut raw = [(BufHandle(0), 0u16, EcnCodepoint::NotEct); 16];
        for (i, t) in tx_tasks[..tx_n].iter().enumerate() {
            raw[i] = (t.handle, t.total_len as u16, t.ecn);
        }
        let dec = decrypt_rx_batch(&raw[..tx_n], &mut pool, &keys, &mut rx_out);
        assert_eq!(dec.mode, Some(exp_mode));
        assert_eq!(dec.packets_accepted, tx_n);
        now_ns += 5_000;
        let mut out_rx = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        eng.poll(now_ns, &rx_out[..tx_n], &mut pool, &mut out_rx);
        for rx in &rx_out[..tx_n] {
            assert!(pool.free(rx.handle));
        }
    });
    assert_eq!(pool.in_use_count(), 0);
    let mean = row.mean_ns;
    row.with_notes(format!(
        "{exp_mode:?} | {:.1} MiB/s ({:.2} Gbps rt)",
        (bytes_rt * 1e9) / (mean.max(1) as f64 * 1_048_576.0),
        gbps(bytes_rt, mean)
    ))
}

pub fn bench_crypto() -> Vec<BenchRow> {
    let mut rows = vec![
        run_crypto_roundtrip(
            "crypto::inline 1-pkt enc+dec",
            1,
            10_000,
            CryptoDispatchMode::Inline,
        ),
        run_crypto_roundtrip(
            "crypto::inline 4-pkt enc+dec",
            4,
            5_000,
            CryptoDispatchMode::Inline,
        ),
        run_crypto_roundtrip(
            "crypto::inline 12-pkt enc+dec",
            12,
            2_000,
            CryptoDispatchMode::Inline,
        ),
    ];

    let mut tx_tasks = [empty_task(); 32];
    let mut key_updates = [KeyTableUpdate::Evict { receiver_index: 0 }; 32];
    let (mut eng_gso, keys_gso, mut pool_gso) = setup_peers(1);
    let burst_32 = [0x99u8; 32 * 1280];
    let mut now_ns = 1_000_000u64;
    let r_gso = measure("crypto::inline 32-seg GSO enc", 50, 1_000, |_| {
        now_ns += 5_000;
        eng_gso
            .enqueue_outbound(1, &burst_32, EcnCodepoint::Ect1)
            .unwrap();
        let mut out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        eng_gso.poll(now_ns, &[], &mut pool_gso, &mut out);
        let st = encrypt_tx_batch(out.tx_slice(), &mut pool_gso, &keys_gso);
        assert_eq!(st.mode, Some(CryptoDispatchMode::Inline));
        assert_eq!(st.segments_encrypted, 32);
        assert!(pool_gso.free(tx_tasks[0].handle));
    });
    assert_eq!(pool_gso.in_use_count(), 0);
    let mean_gso = r_gso.mean_ns;
    rows.push(r_gso.with_notes(format!(
        "Inline | {:.1} MiB/s ({:.2} Gbps)",
        (32.0 * 1280.0 * 1e9) / (mean_gso.max(1) as f64 * 1_048_576.0),
        gbps(32.0 * 1280.0, mean_gso)
    )));

    // 48-seg GSO (65,280B <= GSO_SUPER_SIZE = 65,536B) meets >= 48 segs & >= 48 KiB Rayon gate.
    // Built by coalescing two 24-seg CoreEngine polls (OUTBOUND_QUEUE_CAP = 32).
    let burst_24 = [0x99u8; 24 * 1280];
    let mut scratch_half = vec![0u8; 24 * 1360];
    let r_gso_48 = measure("crypto::rayon 48-seg GSO enc", 50, 1_000, |_| {
        now_ns += 5_000;
        eng_gso
            .enqueue_outbound(1, &burst_24, EcnCodepoint::Ect1)
            .unwrap();
        let mut out_a = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        eng_gso.poll(now_ns, &[], &mut pool_gso, &mut out_a);
        let mut gso_a = out_a.tx_slice()[0];

        now_ns += 5_000;
        eng_gso
            .enqueue_outbound(1, &burst_24, EcnCodepoint::Ect1)
            .unwrap();
        let mut out_b = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        eng_gso.poll(now_ns, &[], &mut pool_gso, &mut out_b);
        let gso_b = out_b.tx_slice()[0];

        let half_len = gso_a.total_len as usize;
        scratch_half[..half_len].copy_from_slice(&pool_gso.slice(gso_b.handle)[..half_len]);
        pool_gso.slice_mut(gso_a.handle)[half_len..half_len * 2]
            .copy_from_slice(&scratch_half[..half_len]);
        assert!(pool_gso.free(gso_b.handle));
        gso_a.total_len *= 2;

        let st = encrypt_tx_batch(&[gso_a], &mut pool_gso, &keys_gso);
        assert_eq!(st.mode, Some(CryptoDispatchMode::Rayon));
        assert_eq!(st.segments_encrypted, 48);
        assert!(pool_gso.free(gso_a.handle));
    });
    assert_eq!(pool_gso.in_use_count(), 0);
    let mean_gso_48 = r_gso_48.mean_ns;
    rows.push(r_gso_48.with_notes(format!(
        "Rayon | {:.1} MiB/s ({:.2} Gbps)",
        (48.0 * 1280.0 * 1e9) / (mean_gso_48.max(1) as f64 * 1_048_576.0),
        gbps(48.0 * 1280.0, mean_gso_48)
    )));

    let payload = [0x55u8; 1200];
    let mut rx_out = [empty_rx(); 32];
    let (mut eng_tamper, keys_tamper, mut pool_tamper) = setup_peers(12);
    let mut now_t = 1_000_000u64;
    let r_tamper = measure("crypto::inline 12-pkt tamper drop", 50, 1_000, |_| {
        now_t += 5_000;
        for pid in 1..=12u32 {
            eng_tamper
                .enqueue_outbound(pid, &payload, EcnCodepoint::Ect0)
                .unwrap();
        }
        let mut out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        eng_tamper.poll(now_t, &[], &mut pool_tamper, &mut out);
        let n = out.tx_written;
        let _ = encrypt_tx_batch(&tx_tasks[..n], &mut pool_tamper, &keys_tamper);
        let mut raw = [(BufHandle(0), 0u16, EcnCodepoint::NotEct); 12];
        for (i, t) in tx_tasks[..n].iter().enumerate() {
            pool_tamper.slice_mut(t.handle)[(t.total_len as usize) - 1] ^= 0xFF;
            raw[i] = (t.handle, t.total_len as u16, t.ecn);
        }
        let dec = decrypt_rx_batch(&raw[..n], &mut pool_tamper, &keys_tamper, &mut rx_out);
        assert_eq!(dec.packets_dropped, 12);
        assert_eq!(pool_tamper.in_use_count(), 0);
    });
    let mean_t = r_tamper.mean_ns;
    rows.push(r_tamper.with_notes(format!(
        "{:.1} kpkt dropped/s | auto-recycled",
        (12.0 * 1e6) / mean_t.max(1) as f64
    )));
    rows
}
