use boundary::{
    BufHandle, BufPool, CipherTask, CoreOutput, DecryptedRx, EcnCodepoint, INNER_IP_UDP_LEN,
    KeyTableUpdate, PAYLOAD_OFFSET, POLY1305_TAG_LEN,
};
use core::net::{IpAddr, Ipv6Addr, SocketAddr};
use green_core::CoreEngine;
use green_core::aspects::MetricsAspect;
use green_core::inner_ip::{InnerTuple, stamp_ipv6_udp};
use green_core::quic_adapter::clamp_quic_payload_mtu;
use green_core::sanstun::PeerConfig;
use green_core::sanstun::handshake::REKEY_AFTER_NS;

fn peer_cfg(peer_id: u32) -> PeerConfig {
    let ip = Ipv6Addr::new(0xfd10, 0x100, 0, 0, 0, 0, 0, peer_id as u16);
    PeerConfig {
        peer_id,
        endpoint: SocketAddr::new(IpAddr::V6(ip), 51820),
        inner_tuple: InnerTuple {
            src_ip: ip.octets(),
            dst_ip: Ipv6Addr::new(0xfd10, 0x100, 0, 0, 0, 0, 0, 1).octets(),
            src_port: 5000,
            dst_port: 4433,
        },
        psk: [0x33; 32],
        remote_pub: [0x55; 32],
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CapturedRun {
    tx_meta: Vec<(u32, u16, u32, u64, EcnCodepoint)>,
    tx_bytes: Vec<Vec<u8>>,
    key_updates: Vec<KeyTableUpdate>,
    wakeups: Vec<Option<u64>>,
    metrics: MetricsAspect,
}

fn run_script(seed_salt: u8) -> CapturedRun {
    let mut engine = CoreEngine::new_with_aspect(MetricsAspect::default(), 1360, [1u8; 32], 0);
    let mut pool = BufPool::new(32, 4);
    let dummy_addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 51820);
    let mut tx_tasks = [CipherTask {
        handle: BufHandle(0),
        total_len: 0,
        gso_size: 0,
        key_id: 0,
        start_nonce: 0,
        ecn: EcnCodepoint::NotEct,
        peer_addr: dummy_addr,
    }; 16];
    let mut key_updates = [KeyTableUpdate::Evict { receiver_index: 0 }; 16];

    let mut out_init = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine
        .add_peer_established(peer_cfg(2), 0, &mut out_init)
        .unwrap();
    let mut recorded_updates = out_init.key_updates_slice().to_vec();

    // Stage 2 inbound packets: valid packet #1, duplicate replay packet #1, and CE-marked packet #2
    let h_rx1 = pool.alloc_single().unwrap();
    let p1 = [seed_salt; 128];
    pool.slice_mut(h_rx1)[PAYLOAD_OFFSET..PAYLOAD_OFFSET + p1.len()].copy_from_slice(&p1);
    stamp_ipv6_udp(
        pool.slice_mut(h_rx1),
        &peer_cfg(2).inner_tuple,
        p1.len(),
        EcnCodepoint::Ect0,
    )
    .unwrap();

    let h_rx2 = pool.alloc_single().unwrap();
    let p2 = [seed_salt.wrapping_add(1); 128];
    pool.slice_mut(h_rx2)[PAYLOAD_OFFSET..PAYLOAD_OFFSET + p2.len()].copy_from_slice(&p2);
    stamp_ipv6_udp(
        pool.slice_mut(h_rx2),
        &peer_cfg(2).inner_tuple,
        p2.len(),
        EcnCodepoint::Ce,
    )
    .unwrap();

    let rx_batch = [
        DecryptedRx {
            handle: h_rx1,
            payload_len: (INNER_IP_UDP_LEN + p1.len()) as u16,
            peer_id: 2,
            nonce: 10,
            ecn: EcnCodepoint::Ect0,
        },
        DecryptedRx {
            handle: h_rx1,
            payload_len: (INNER_IP_UDP_LEN + p1.len()) as u16,
            peer_id: 2,
            nonce: 10,
            ecn: EcnCodepoint::Ect0,
        },
        DecryptedRx {
            handle: h_rx2,
            payload_len: (INNER_IP_UDP_LEN + p2.len()) as u16,
            peer_id: 2,
            nonce: 9,
            ecn: EcnCodepoint::Ce,
        },
    ];

    engine
        .enqueue_outbound(2, &[0x7A; 3000], EcnCodepoint::Ect1)
        .unwrap();

    let mut tx_meta = Vec::new();
    let mut tx_bytes = Vec::new();
    let mut wakeups = Vec::new();

    for &now_ns in &[5_000_000u64, REKEY_AFTER_NS + 5_000_000] {
        let batch = if now_ns == 5_000_000 {
            &rx_batch[..]
        } else {
            &[]
        };
        if now_ns > 5_000_000 {
            engine
                .enqueue_outbound(2, &[0x99; 512], EcnCodepoint::NotEct)
                .unwrap();
        }
        let mut out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        engine.poll(now_ns, batch, &mut pool, &mut out);
        for task in out.tx_slice() {
            tx_meta.push((
                task.total_len,
                task.gso_size,
                task.key_id,
                task.start_nonce,
                task.ecn,
            ));
            tx_bytes.push(pool.slice(task.handle)[..task.total_len as usize].to_vec());
            pool.free(task.handle);
        }
        recorded_updates.extend_from_slice(out.key_updates_slice());
        wakeups.push(out.next_wakeup_ns);
    }

    CapturedRun {
        tx_meta,
        tx_bytes,
        key_updates: recorded_updates,
        wakeups,
        metrics: engine.aspect,
    }
}

#[test]
fn core_engine_is_byte_identical_across_identical_inputs() {
    let run_a = run_script(0x11);
    let run_b = run_script(0x11);
    assert_eq!(run_a, run_b);
    assert_eq!(run_a.metrics.rx_accepted, 2);
    assert_eq!(run_a.metrics.rx_dropped, 1, "duplicate nonce must drop");
    assert_eq!(run_a.metrics.rekeys, 1);
}

#[test]
fn mtu_and_tailroom_gate_holds_for_all_pmtu_and_payload_sizes() {
    let dummy_addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 51820);
    let mut tx_tasks = [CipherTask {
        handle: BufHandle(0),
        total_len: 0,
        gso_size: 0,
        key_id: 0,
        start_nonce: 0,
        ecn: EcnCodepoint::NotEct,
        peer_addr: dummy_addr,
    }; 32];
    let mut key_updates = [KeyTableUpdate::Evict { receiver_index: 0 }; 4];

    for outer_pmtu in [1280u16, 1360, 1420, 1500, 1800, 2048, 4096, 9000] {
        let max_quic = clamp_quic_payload_mtu(outer_pmtu);
        assert!(PAYLOAD_OFFSET + (max_quic as usize) + POLY1305_TAG_LEN <= outer_pmtu as usize);

        let mut engine = CoreEngine::new(outer_pmtu, [2u8; 32], 0);
        let mut pool = BufPool::new(64, 8);
        {
            let mut init_out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
            engine
                .add_peer_established(peer_cfg(1), 0, &mut init_out)
                .unwrap();
        }

        for payload_len in [1usize, 64, 1200, 1340, 2500, 8192] {
            let payload = vec![0x5Eu8; payload_len];
            engine
                .enqueue_outbound(1, &payload, EcnCodepoint::Ect0)
                .unwrap();
            let mut out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
            engine.poll(1_000_000, &[], &mut pool, &mut out);

            for task in out.tx_slice() {
                assert!(task.total_len as usize <= pool.capacity(task.handle));
                if task.gso_size > 0 {
                    assert!(task.gso_size <= outer_pmtu);
                    let quic_len = (task.gso_size as usize) - PAYLOAD_OFFSET - POLY1305_TAG_LEN;
                    assert!(PAYLOAD_OFFSET + quic_len + POLY1305_TAG_LEN <= outer_pmtu as usize);
                } else {
                    assert!(task.total_len as usize <= outer_pmtu as usize);
                    let quic_len = (task.total_len as usize) - PAYLOAD_OFFSET - POLY1305_TAG_LEN;
                    assert!(PAYLOAD_OFFSET + quic_len + POLY1305_TAG_LEN <= outer_pmtu as usize);
                }
                pool.free(task.handle);
            }
        }
    }
}
