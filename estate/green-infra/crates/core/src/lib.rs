#![forbid(unsafe_code)]

pub mod aspects;
pub mod dag;
pub mod inner_ip;
pub mod quic_adapter;
pub mod sanstun;
pub mod timer_wheel;

use aspects::{DropReason, NoopAspect, PollAspect, TimerTag};
use boundary::{
    BufPool, CipherTask, CoreOutput, DecryptedRx, EcnCodepoint, GSO_SUPER_SIZE, PAYLOAD_OFFSET,
    SliceWriter,
};
use dag::{DagSignal, DagStreamBridge};
use inner_ip::{stamp_ipv6_udp, strip_ipv6_udp};
use quic_adapter::{QuicAdapter, QuicAdapterError};
use sanstun::{PeerConfig, SanstunPlane, handshake::REKEY_AFTER_NS};
use timer_wheel::{TimerHandle, TimerWheel};

const MAX_TIMERS_PER_POLL: usize = 32;

/// Tier 2 single-threaded, deterministic, zero-allocation Sans-I/O engine.
pub struct CoreEngine<A: PollAspect = NoopAspect> {
    pub sanstun: SanstunPlane,
    pub quic: QuicAdapter,
    pub timers: TimerWheel,
    pub dag: DagStreamBridge,
    pub aspect: A,
}

impl CoreEngine<NoopAspect> {
    pub fn new(outer_pmtu: u16, local_pub: [u8; 32], start_ns: u64) -> Self {
        Self::new_with_aspect(NoopAspect, outer_pmtu, local_pub, start_ns)
    }
}

impl<A: PollAspect> CoreEngine<A> {
    pub fn new_with_aspect(aspect: A, outer_pmtu: u16, local_pub: [u8; 32], start_ns: u64) -> Self {
        Self {
            sanstun: SanstunPlane::new(local_pub),
            quic: QuicAdapter::new(outer_pmtu),
            timers: TimerWheel::new(start_ns),
            dag: DagStreamBridge::new(),
            aspect,
        }
    }

    pub fn add_peer_established(
        &mut self,
        cfg: PeerConfig,
        now_ns: u64,
        out: &mut CoreOutput<'_>,
    ) -> Option<(u32, Option<TimerHandle>)> {
        let idx = self.sanstun.add_peer_established(cfg, now_ns, out)?;
        let rekey_handle = self.timers.schedule(
            now_ns.saturating_add(REKEY_AFTER_NS),
            TimerTag::Rekey {
                peer_id: cfg.peer_id,
            },
        );
        Some((idx, rekey_handle))
    }

    pub fn enqueue_outbound(
        &mut self,
        peer_id: u32,
        payload: &[u8],
        ecn: EcnCodepoint,
    ) -> Result<usize, QuicAdapterError> {
        self.quic.enqueue_payload(peer_id, payload, ecn)
    }

    /// Runs one deterministic zero-allocation poll cycle against `now_ns` and `rx_batch`.
    pub fn poll(
        &mut self,
        now_ns: u64,
        rx_batch: &[DecryptedRx],
        pool: &mut BufPool,
        out: &mut CoreOutput<'_>,
    ) {
        self.aspect.on_poll_start(now_ns, rx_batch.len());

        // 1. Process pre-decrypted inbound packets from shell
        for rx in rx_batch {
            if !self.sanstun.accept_rx(rx) {
                self.aspect
                    .on_rx_dropped(rx.peer_id, DropReason::ReplayRejected);
                continue;
            }
            let raw = pool.slice(rx.handle);
            let parsed = match strip_ipv6_udp(raw, rx.payload_len as usize) {
                Ok(p) => p,
                Err(_) => {
                    self.aspect
                        .on_rx_dropped(rx.peer_id, DropReason::InvalidInnerHeader);
                    continue;
                }
            };
            let quic_slice = &raw[PAYLOAD_OFFSET..PAYLOAD_OFFSET + parsed.quic_payload_len];
            let effective_ecn = if parsed.ecn != EcnCodepoint::NotEct {
                parsed.ecn
            } else {
                rx.ecn
            };
            if let Some(tag) = self.quic.accept_inbound(quic_slice, effective_ecn) {
                let _ = self.dag.push_signal(DagSignal {
                    peer_id: rx.peer_id,
                    tag,
                    ecn: effective_ecn,
                    payload_len: parsed.quic_payload_len as u16,
                });
            }
            self.aspect
                .on_rx_accepted(rx.peer_id, rx.nonce, parsed.quic_payload_len as u16);
        }

        // 2. Advance 3-level timer wheel
        let mut fired = [TimerTag::QuicIdle { conn_slot: 0 }; MAX_TIMERS_PER_POLL];
        let mut fired_count = 0usize;
        {
            let mut writer = SliceWriter::new(&mut fired, &mut fired_count);
            self.timers.advance(now_ns, &mut writer);
        }
        for &tag in &fired[..fired_count] {
            self.aspect.on_timer_fired(tag, now_ns);
            if let TimerTag::Rekey { peer_id } = tag
                && let Some((new_idx, next_rekey_ns)) =
                    self.sanstun.rekey_peer(peer_id, now_ns, out)
            {
                self.aspect.on_rekey(peer_id, new_idx);
                let _ = self
                    .timers
                    .schedule(next_rekey_ns, TimerTag::Rekey { peer_id });
            }
        }

        // 3. Emit outbound packets with GSO contiguity and zero heap allocations
        self.flush_outbound(pool, out);
        out.next_wakeup_ns = self.timers.next_wakeup_ns();
    }

    fn flush_outbound(&mut self, pool: &mut BufPool, out: &mut CoreOutput<'_>) {
        while out.tx_written < out.tx_tasks.len() {
            let Some(first) = self.quic.peek_outbound().copied() else {
                break;
            };
            let seg_len = QuicAdapter::wire_len(first.len as usize);
            let max_gso_segs = GSO_SUPER_SIZE / seg_len;

            if self.quic.next_two_match()
                && max_gso_segs >= 2
                && let Some(gso_handle) = pool.alloc_gso()
            {
                let mut seg_count = 0usize;
                let mut offset = 0usize;
                let tuple = match self.sanstun.peer_tuple(first.peer_id) {
                    Some(t) => t,
                    None => {
                        pool.free(gso_handle);
                        let _ = self.quic.pop_outbound();
                        continue;
                    }
                };

                while seg_count < max_gso_segs {
                    let Some(next) = self.quic.peek_outbound() else {
                        break;
                    };
                    if next.peer_id != first.peer_id
                        || next.len != first.len
                        || next.ecn != first.ecn
                    {
                        break;
                    }
                    let frame = self.quic.pop_outbound().unwrap();
                    let quic_len = frame.len as usize;
                    let seg_buf = &mut pool.slice_mut(gso_handle)[offset..offset + seg_len];
                    seg_buf[PAYLOAD_OFFSET..PAYLOAD_OFFSET + quic_len]
                        .copy_from_slice(&frame.bytes[..quic_len]);
                    let _ = stamp_ipv6_udp(seg_buf, &tuple, quic_len, frame.ecn);
                    seg_count += 1;
                    offset += seg_len;
                }

                if seg_count > 0
                    && let Some((key_id, start_nonce, peer_addr)) =
                        self.sanstun.reserve_tx(first.peer_id, seg_count as u64)
                {
                    let super_buf = pool.slice_mut(gso_handle);
                    for i in 0..seg_count {
                        let seg_start = i * seg_len;
                        SanstunPlane::stamp_wg_header(
                            &mut super_buf[seg_start..seg_start + seg_len],
                            key_id,
                            start_nonce + i as u64,
                        );
                    }
                    let task = CipherTask {
                        handle: gso_handle,
                        total_len: offset as u32,
                        gso_size: if seg_count > 1 { seg_len as u16 } else { 0 },
                        key_id,
                        start_nonce,
                        ecn: first.ecn,
                        peer_addr,
                    };
                    self.aspect.on_tx_emitted(&task);
                    let _ = out.push_tx(task);
                    continue;
                }
                pool.free(gso_handle);
                break;
            }

            let Some(single_handle) = pool.alloc_single() else {
                break;
            };
            let Some(frame) = self.quic.pop_outbound() else {
                pool.free(single_handle);
                break;
            };
            let Some(tuple) = self.sanstun.peer_tuple(frame.peer_id) else {
                pool.free(single_handle);
                continue;
            };
            let Some((key_id, start_nonce, peer_addr)) = self.sanstun.reserve_tx(frame.peer_id, 1)
            else {
                pool.free(single_handle);
                continue;
            };

            let quic_len = frame.len as usize;
            let pkt = &mut pool.slice_mut(single_handle)[..seg_len];
            pkt[PAYLOAD_OFFSET..PAYLOAD_OFFSET + quic_len]
                .copy_from_slice(&frame.bytes[..quic_len]);
            let _ = stamp_ipv6_udp(pkt, &tuple, quic_len, frame.ecn);
            SanstunPlane::stamp_wg_header(pkt, key_id, start_nonce);

            let task = CipherTask {
                handle: single_handle,
                total_len: seg_len as u32,
                gso_size: 0,
                key_id,
                start_nonce,
                ecn: frame.ecn,
                peer_addr,
            };
            self.aspect.on_tx_emitted(&task);
            let _ = out.push_tx(task);
        }
    }
}
