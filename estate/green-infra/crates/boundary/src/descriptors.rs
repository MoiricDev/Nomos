use crate::buf_pool::BufHandle;
use crate::key_table::KeyTableUpdate;
use crate::ring::SliceWriter;
use core::net::SocketAddr;

/// RFC 3168 Explicit Congestion Notification codepoints.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
#[repr(u8)]
pub enum EcnCodepoint {
    #[default]
    NotEct = 0b00,
    Ect1 = 0b01,
    Ect0 = 0b10,
    Ce = 0b11,
}

impl EcnCodepoint {
    #[inline]
    pub const fn from_bits(bits: u8) -> Self {
        match bits & 0b11 {
            0b01 => Self::Ect1,
            0b10 => Self::Ect0,
            0b11 => Self::Ce,
            _ => Self::NotEct,
        }
    }

    #[inline]
    pub const fn to_bits(self) -> u8 {
        self as u8
    }
}

/// Outbound encryption and UDP transmission task emitted by `CoreEngine::poll`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct CipherTask {
    pub handle: BufHandle,
    /// Total bytes across all coalesced GSO segments.
    pub total_len: u32,
    /// Stride per segment (`0` for a single non-GSO packet).
    pub gso_size: u16,
    pub key_id: u32,
    /// Segment `i` encrypts with `start_nonce + i`.
    pub start_nonce: u64,
    pub ecn: EcnCodepoint,
    pub peer_addr: SocketAddr,
}

/// Inbound verified packet descriptor passed from `shell` into `CoreEngine::poll`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct DecryptedRx {
    pub handle: BufHandle,
    /// Inner IPv6+UDP+QUIC payload length after stripping 16B WG header and 16B Poly1305 tag.
    pub payload_len: u16,
    pub peer_id: u32,
    pub nonce: u64,
    pub ecn: EcnCodepoint,
}

/// Caller-supplied zero-alloc output slices written by `CoreEngine::poll`.
pub struct CoreOutput<'a> {
    pub tx_tasks: &'a mut [CipherTask],
    pub tx_written: usize,
    pub key_updates: &'a mut [KeyTableUpdate],
    pub key_updates_written: usize,
    pub next_wakeup_ns: Option<u64>,
}

impl<'a> CoreOutput<'a> {
    pub fn new(tx_tasks: &'a mut [CipherTask], key_updates: &'a mut [KeyTableUpdate]) -> Self {
        Self {
            tx_tasks,
            tx_written: 0,
            key_updates,
            key_updates_written: 0,
            next_wakeup_ns: None,
        }
    }

    pub fn push_tx(&mut self, task: CipherTask) -> bool {
        let mut writer = SliceWriter::new(self.tx_tasks, &mut self.tx_written);
        writer.push(task)
    }

    pub fn push_key_update(&mut self, update: KeyTableUpdate) -> bool {
        let mut writer = SliceWriter::new(self.key_updates, &mut self.key_updates_written);
        writer.push(update)
    }

    pub fn tx_slice(&self) -> &[CipherTask] {
        &self.tx_tasks[..self.tx_written]
    }

    pub fn key_updates_slice(&self) -> &[KeyTableUpdate] {
        &self.key_updates[..self.key_updates_written]
    }
}
