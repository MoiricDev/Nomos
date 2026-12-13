use boundary::{
    BufPool, CipherTask, CoreOutput, DecryptedRx, EcnCodepoint, INNER_IP_UDP_LEN, KeyTableUpdate,
    PAYLOAD_OFFSET,
};
use core::net::{IpAddr, Ipv6Addr, SocketAddr};
use green_core::CoreEngine;
use green_core::aspects::MetricsAspect;
use green_core::inner_ip::{InnerTuple, stamp_ipv6_udp};
use green_core::sanstun::PeerConfig;
use green_core::sanstun::handshake::REKEY_AFTER_NS;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct CountingAlloc;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Acquire) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Acquire) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Acquire) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn test_peer(peer_id: u32) -> PeerConfig {
    let ip = Ipv6Addr::new(0xfd10, 0x100, 0, 0, 0, 0, 0, 2);
    PeerConfig {
        peer_id,
        endpoint: SocketAddr::new(IpAddr::V6(ip), 51820),
        inner_tuple: InnerTuple {
            src_ip: ip.octets(),
            dst_ip: Ipv6Addr::new(0xfd10, 0x100, 0, 0, 0, 0, 0, 1).octets(),
            src_port: 4000,
            dst_port: 4433,
        },
        psk: [7u8; 32],
        remote_pub: [9u8; 32],
    }
}

#[test]
fn core_engine_poll_performs_zero_heap_allocations_across_rx_tx_gso_and_rekey() {
    let mut engine = Box::new(CoreEngine::new_with_aspect(
        MetricsAspect::default(),
        1420,
        [1u8; 32],
        0,
    ));
    let mut pool = BufPool::new(32, 4);

    let dummy_addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 51820);
    let mut tx_tasks = [CipherTask {
        handle: boundary::BufHandle(0),
        total_len: 0,
        gso_size: 0,
        key_id: 0,
        start_nonce: 0,
        ecn: EcnCodepoint::NotEct,
        peer_addr: dummy_addr,
    }; 16];
    let mut key_updates = [KeyTableUpdate::Evict { receiver_index: 0 }; 16];

    {
        let mut init_out = CoreOutput::new(&mut tx_tasks, &mut key_updates);
        engine
            .add_peer_established(test_peer(1), 0, &mut init_out)
            .unwrap();
    }

    // Prepare 1 pre-decrypted inbound packet in BufPool
    let rx_handle = pool.alloc_single().unwrap();
    let rx_payload = [0x42u8; 64];
    {
        let buf = pool.slice_mut(rx_handle);
        buf[PAYLOAD_OFFSET..PAYLOAD_OFFSET + rx_payload.len()].copy_from_slice(&rx_payload);
        stamp_ipv6_udp(
            buf,
            &test_peer(1).inner_tuple,
            rx_payload.len(),
            EcnCodepoint::Ce,
        )
        .unwrap();
    }
    let rx_batch = [DecryptedRx {
        handle: rx_handle,
        payload_len: (INNER_IP_UDP_LEN + rx_payload.len()) as u16,
        peer_id: 1,
        nonce: 1,
        ecn: EcnCodepoint::Ce,
    }];

    // Prepare 8 equal-sized (1420 - 80 = 1340B) outbound segments to trigger GSO coalescing
    let outbound_burst = [0xABu8; 8 * 1340];

    // Steady-state hot path: MUST perform 0 heap allocations!
    ALLOC_COUNT.store(0, Ordering::SeqCst);
    COUNTING.store(true, Ordering::SeqCst);

    let enqueued = engine
        .enqueue_outbound(1, &outbound_burst, EcnCodepoint::Ect0)
        .unwrap();
    let mut out1 = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(10_000_000, &rx_batch, &mut pool, &mut out1);
    let tx_written_1 = out1.tx_written;
    let next_wakeup = out1.next_wakeup_ns;

    let mut out2 = CoreOutput::new(&mut tx_tasks, &mut key_updates);
    engine.poll(REKEY_AFTER_NS + 1_000_000, &[], &mut pool, &mut out2);
    let key_upd_2 = out2.key_updates_written;

    COUNTING.store(false, Ordering::SeqCst);

    assert_eq!(
        ALLOC_COUNT.load(Ordering::SeqCst),
        0,
        "CoreEngine::poll allocated on the heap!"
    );
    assert_eq!(enqueued, 8);
    assert_eq!(
        tx_written_1, 1,
        "8 matching segments must coalesce into 1 GSO task"
    );
    assert!(tx_tasks[0].gso_size > 0);
    assert!(next_wakeup.is_some());
    assert_eq!(key_upd_2, 1, "rekey timer must emit KeyTableUpdate::Insert");
    assert_eq!(engine.aspect.rx_accepted, 1);
    assert_eq!(engine.aspect.tx_gso_batches, 1);
    assert_eq!(engine.aspect.rekeys, 1);
    assert_eq!(engine.quic.ecn_ce_marks, 1);
}
