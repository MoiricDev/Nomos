/// Stable identifier for a WireGuard tunnel peer.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct PeerId(pub u32);

/// Symmetric session key bound to a `peer_id`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SessionKey {
    pub peer_id: u32,
    pub key: [u8; 32],
}

/// Atomic key table mutation emitted by `core` for `shell` (`ArcSwap<KeyTable>`).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum KeyTableUpdate {
    Insert {
        receiver_index: u32,
        peer_id: u32,
        key: [u8; 32],
    },
    Evict {
        receiver_index: u32,
    },
}
