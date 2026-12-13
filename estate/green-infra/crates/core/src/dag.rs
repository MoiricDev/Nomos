use boundary::{EcnCodepoint, RingBuf};

pub use green_reconciler::*;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct DagSignal {
    pub peer_id: u32,
    pub tag: u32,
    pub ecn: EcnCodepoint,
    pub payload_len: u16,
}

/// Zero-alloc bridge capturing inbound QUIC stream signals for `ReconcilerCore`.
#[derive(Debug, Default)]
pub struct DagStreamBridge {
    signals: RingBuf<DagSignal, 32>,
}

impl DagStreamBridge {
    pub const fn new() -> Self {
        Self {
            signals: RingBuf::new(),
        }
    }

    pub fn push_signal(&mut self, sig: DagSignal) -> bool {
        self.signals.push(sig)
    }

    pub fn pop_signal(&mut self) -> Option<DagSignal> {
        self.signals.pop()
    }

    pub fn len(&self) -> usize {
        self.signals.len()
    }

    pub fn is_empty(&self) -> bool {
        self.signals.is_empty()
    }
}
