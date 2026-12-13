use boundary::{
    EcnCodepoint, PAYLOAD_OFFSET, POLY1305_TAG_LEN, RingBuf, SINGLE_SLOT_SIZE, TUNNEL_OVERHEAD,
};

/// Maximum QUIC payload that fits inside a `SINGLE_SLOT_SIZE` (`2048 - 80 = 1968`).
pub const MAX_SINGLE_QUIC_PAYLOAD: usize = SINGLE_SLOT_SIZE - TUNNEL_OVERHEAD;
pub const OUTBOUND_QUEUE_CAP: usize = 32;

/// Clamps QUIC payload MTU to `min(outer_pmtu - 80, MAX_SINGLE_QUIC_PAYLOAD)`.
/// Guarantees `64 + quic_payload_len + 16 <= outer_pmtu` for every emitted packet.
#[inline]
pub const fn clamp_quic_payload_mtu(outer_pmtu: u16) -> u16 {
    let tunnel_clamped = outer_pmtu.saturating_sub(TUNNEL_OVERHEAD as u16);
    if tunnel_clamped < MAX_SINGLE_QUIC_PAYLOAD as u16 {
        tunnel_clamped
    } else {
        MAX_SINGLE_QUIC_PAYLOAD as u16
    }
}

#[derive(Copy, Clone, Debug)]
pub struct StagedFrame {
    pub peer_id: u32,
    pub ecn: EcnCodepoint,
    pub len: u16,
    pub bytes: [u8; MAX_SINGLE_QUIC_PAYLOAD],
}

impl Default for StagedFrame {
    fn default() -> Self {
        Self {
            peer_id: 0,
            ecn: EcnCodepoint::NotEct,
            len: 0,
            bytes: [0u8; MAX_SINGLE_QUIC_PAYLOAD],
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum QuicAdapterError {
    ZeroPayloadMtu,
    OutboundQueueFull,
}

/// Zero-allocation QUIC adapter managing MTU clamping, ECN tracking, and GSO coalescing.
pub struct QuicAdapter {
    outer_pmtu: u16,
    pub ecn_ce_marks: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    outbound: RingBuf<StagedFrame, OUTBOUND_QUEUE_CAP>,
}

impl QuicAdapter {
    pub fn new(outer_pmtu: u16) -> Self {
        Self {
            outer_pmtu,
            ecn_ce_marks: 0,
            rx_bytes: 0,
            tx_bytes: 0,
            outbound: RingBuf::new(),
        }
    }

    pub fn outer_pmtu(&self) -> u16 {
        self.outer_pmtu
    }

    pub fn set_outer_pmtu(&mut self, outer_pmtu: u16) {
        self.outer_pmtu = outer_pmtu;
    }

    pub fn max_quic_payload(&self) -> usize {
        clamp_quic_payload_mtu(self.outer_pmtu) as usize
    }

    /// Segments `payload` into clamped QUIC frames (`<= outer_pmtu - 80`) in the zero-alloc queue.
    pub fn enqueue_payload(
        &mut self,
        peer_id: u32,
        payload: &[u8],
        ecn: EcnCodepoint,
    ) -> Result<usize, QuicAdapterError> {
        let max_seg = self.max_quic_payload();
        if max_seg == 0 {
            return Err(QuicAdapterError::ZeroPayloadMtu);
        }
        if payload.is_empty() {
            let frame = StagedFrame {
                peer_id,
                ecn,
                len: 0,
                bytes: [0u8; MAX_SINGLE_QUIC_PAYLOAD],
            };
            if !self.outbound.push(frame) {
                return Err(QuicAdapterError::OutboundQueueFull);
            }
            return Ok(1);
        }

        let mut pushed = 0usize;
        for chunk in payload.chunks(max_seg) {
            let mut frame = StagedFrame {
                peer_id,
                ecn,
                len: chunk.len() as u16,
                bytes: [0u8; MAX_SINGLE_QUIC_PAYLOAD],
            };
            frame.bytes[..chunk.len()].copy_from_slice(chunk);
            if !self.outbound.push(frame) {
                return Err(QuicAdapterError::OutboundQueueFull);
            }
            pushed += 1;
        }
        Ok(pushed)
    }

    /// Records inbound QUIC payload bytes and ECN congestion marks without heap allocation.
    pub fn accept_inbound(&mut self, quic_payload: &[u8], ecn: EcnCodepoint) -> Option<u32> {
        self.rx_bytes = self.rx_bytes.saturating_add(quic_payload.len() as u64);
        if ecn == EcnCodepoint::Ce {
            self.ecn_ce_marks += 1;
        }
        if quic_payload.len() >= 4 {
            Some(u32::from_le_bytes([
                quic_payload[0],
                quic_payload[1],
                quic_payload[2],
                quic_payload[3],
            ]))
        } else {
            None
        }
    }

    pub fn peek_outbound(&self) -> Option<&StagedFrame> {
        self.outbound.peek()
    }

    pub fn next_two_match(&self) -> bool {
        matches!(
            (self.outbound.peek_at(0), self.outbound.peek_at(1)),
            (Some(a), Some(b)) if a.peer_id == b.peer_id && a.len == b.len && a.ecn == b.ecn
        )
    }

    pub fn pop_outbound(&mut self) -> Option<StagedFrame> {
        let frame = self.outbound.pop()?;
        self.tx_bytes = self.tx_bytes.saturating_add(frame.len as u64);
        Some(frame)
    }

    pub fn pending_count(&self) -> usize {
        self.outbound.len()
    }

    /// Computes total packet bytes (`64 + quic_len + 16`) for a segment.
    #[inline]
    pub const fn wire_len(quic_len: usize) -> usize {
        PAYLOAD_OFFSET + quic_len + POLY1305_TAG_LEN
    }
}
