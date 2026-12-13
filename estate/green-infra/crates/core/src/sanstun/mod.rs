pub mod handshake;
mod handshake_crypto;
pub mod replay;

use crate::inner_ip::InnerTuple;
use boundary::{CoreOutput, DecryptedRx, KeyTableUpdate, WG_HEADER_LEN};
use core::net::SocketAddr;
use handshake::{HandshakeState, REKEY_AFTER_NS, StaticKeypair, complete_handshake};
use replay::ReplayWindow;

pub const MAX_PEERS: usize = 16;
const WG_TYPE_TRANSPORT: u32 = 4;

/// Static configuration for a WireGuard peer managed by [`SanstunPlane`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PeerConfig {
    pub peer_id: u32,
    pub endpoint: SocketAddr,
    pub inner_tuple: InnerTuple,
    pub psk: [u8; 32],
    pub remote_pub: [u8; 32],
}

#[derive(Clone, Debug)]
struct PeerSlot {
    cfg: PeerConfig,
    handshake: HandshakeState,
    replay: ReplayWindow,
    tx_nonce: u64,
    active_key_id: u32,
    prev_key_id: Option<u32>,
}

/// Zero-allocation WireGuard control plane managing nonces, replay windows, and rekeys.
pub struct SanstunPlane {
    local_static: StaticKeypair,
    next_receiver_index: u32,
    peers: [Option<PeerSlot>; MAX_PEERS],
}

impl SanstunPlane {
    pub fn new(local_secret: [u8; 32]) -> Self {
        Self {
            local_static: StaticKeypair::from_secret_bytes(local_secret),
            next_receiver_index: 1,
            peers: core::array::from_fn(|_| None),
        }
    }

    pub const fn local_public_bytes(&self) -> [u8; 32] {
        self.local_static.public_bytes()
    }

    /// Registers a peer and establishes an initial `Noise_IKpsk2` session, emitting its [`KeyTableUpdate`].
    pub fn add_peer_established(
        &mut self,
        cfg: PeerConfig,
        now_ns: u64,
        out: &mut CoreOutput<'_>,
    ) -> Option<u32> {
        let slot_pos = self.peers.iter().position(Option::is_none)?;
        let receiver_index = self.alloc_index();
        let (handshake, key_update) = complete_handshake(
            cfg.peer_id,
            receiver_index,
            &cfg.psk,
            &self.local_static,
            &cfg.remote_pub,
            now_ns,
        );
        if !out.push_key_update(key_update) {
            return None;
        }
        self.peers[slot_pos] = Some(PeerSlot {
            cfg,
            handshake,
            replay: ReplayWindow::new(),
            tx_nonce: 0,
            active_key_id: receiver_index,
            prev_key_id: None,
        });
        Some(receiver_index)
    }

    pub fn peer_tuple(&self, peer_id: u32) -> Option<InnerTuple> {
        self.find_peer(peer_id).map(|p| p.cfg.inner_tuple)
    }

    pub fn accept_rx(&mut self, rx: &DecryptedRx) -> bool {
        let Some(slot) = self.find_peer_mut(rx.peer_id) else {
            return false;
        };
        if !matches!(slot.handshake, HandshakeState::Established { .. }) {
            return false;
        }
        slot.replay.check_and_accept(rx.nonce)
    }

    /// Reserves `segments` contiguous nonces and returns `(key_id, start_nonce, peer_addr)`.
    pub fn reserve_tx(&mut self, peer_id: u32, segments: u64) -> Option<(u32, u64, SocketAddr)> {
        let slot = self.find_peer_mut(peer_id)?;
        let start_nonce = slot.tx_nonce;
        slot.tx_nonce = slot.tx_nonce.checked_add(segments.max(1))?;
        Some((slot.active_key_id, start_nonce, slot.cfg.endpoint))
    }

    /// Rotates a peer's session keys on rekey timer expiration, emitting Insert & Evict updates.
    pub fn rekey_peer(
        &mut self,
        peer_id: u32,
        now_ns: u64,
        out: &mut CoreOutput<'_>,
    ) -> Option<(u32, u64)> {
        let next_idx = self.alloc_index();
        let local_static = self.local_static.clone();
        let slot = self.find_peer_mut(peer_id)?;

        let old_active = slot.active_key_id;
        let old_prev = slot.prev_key_id.replace(old_active);
        if let Some(evict_id) = old_prev {
            let _ = out.push_key_update(KeyTableUpdate::Evict {
                receiver_index: evict_id,
            });
        }

        let (handshake, insert_upd) = complete_handshake(
            slot.cfg.peer_id,
            next_idx,
            &slot.cfg.psk,
            &local_static,
            &slot.cfg.remote_pub,
            now_ns,
        );
        if !out.push_key_update(insert_upd) {
            return None;
        }
        slot.handshake = handshake;
        slot.active_key_id = next_idx;
        slot.tx_nonce = 0;
        Some((next_idx, now_ns.saturating_add(REKEY_AFTER_NS)))
    }

    pub fn stamp_wg_header(buf: &mut [u8], receiver_index: u32, nonce: u64) {
        debug_assert!(buf.len() >= WG_HEADER_LEN);
        buf[0..4].copy_from_slice(&receiver_index.to_le_bytes());
        buf[4..8].copy_from_slice(&WG_TYPE_TRANSPORT.to_le_bytes());
        buf[8..16].copy_from_slice(&nonce.to_le_bytes());
    }

    fn alloc_index(&mut self) -> u32 {
        let idx = self.next_receiver_index;
        self.next_receiver_index = self.next_receiver_index.wrapping_add(1).max(1);
        idx
    }

    fn find_peer(&self, peer_id: u32) -> Option<&PeerSlot> {
        self.peers
            .iter()
            .flatten()
            .find(|p| p.cfg.peer_id == peer_id)
    }

    fn find_peer_mut(&mut self, peer_id: u32) -> Option<&mut PeerSlot> {
        self.peers
            .iter_mut()
            .flatten()
            .find(|p| p.cfg.peer_id == peer_id)
    }
}
