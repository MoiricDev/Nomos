use crate::sanstun::handshake_crypto::{ct_eq, dh_x25519, kdf1, kdf2, kdf3, mix_hash};
use boundary::KeyTableUpdate;
use zeroize::{Zeroize, ZeroizeOnDrop};

pub use crate::sanstun::handshake_crypto::StaticKeypair;

/// Rekey interval (120 seconds in nanoseconds).
pub const REKEY_AFTER_NS: u64 = 120_000_000_000;

const CONSTRUCTION: &[u8] = b"Noise_IKpsk2_25519_ChaChaPoly_BLAKE3";
const IDENTIFIER: &[u8] = b"GreenInfraSanstun v1";

/// Deterministic `Noise_IKpsk2` session state machine.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HandshakeState {
    Idle,
    InitiatorSent {
        ephemeral_pub: [u8; 32],
        sent_at_ns: u64,
    },
    Established {
        session_id: u32,
        tx_key: [u8; 32],
        rx_key: [u8; 32],
        established_at_ns: u64,
    },
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SessionKeys {
    pub tx_key: [u8; 32],
    pub rx_key: [u8; 32],
}

/// Type 1 Noise_IKpsk2 initiation transcript carrying ephemeral X25519 public key.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct HandshakeInitiation {
    pub sender_index: u32,
    pub ephemeral_pub: [u8; 32],
    pub initiator_static_pub: [u8; 32],
    pub mac: [u8; 32],
}

/// Type 2 Noise_IKpsk2 response transcript carrying responder ephemeral X25519 public key.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct HandshakeResponse {
    pub responder_index: u32,
    pub receiver_index: u32,
    pub ephemeral_pub: [u8; 32],
    pub mac: [u8; 32],
}

/// Ephemeral initiator state retained between sending Type 1 and consuming Type 2.
pub struct InitiatorHandshake {
    ephemeral_sk: [u8; 32],
    chaining_key: [u8; 32],
    hash: [u8; 32],
    sender_index: u32,
    local_static: StaticKeypair,
}

impl Drop for InitiatorHandshake {
    fn drop(&mut self) {
        self.ephemeral_sk.zeroize();
        self.chaining_key.zeroize();
    }
}

impl ZeroizeOnDrop for InitiatorHandshake {}

/// Initiates an X25519 Ephemeral+Static `Noise_IKpsk2` handshake (`es` + `ss`).
pub fn initiate_handshake(
    local_static: &StaticKeypair,
    ephemeral_secret: [u8; 32],
    remote_pub: &[u8; 32],
    sender_index: u32,
) -> (InitiatorHandshake, HandshakeInitiation) {
    let mut ck = *blake3::hash(CONSTRUCTION).as_bytes();
    let mut h = mix_hash(&ck, IDENTIFIER);
    h = mix_hash(&h, remote_pub);

    let eph = StaticKeypair::from_secret_bytes(ephemeral_secret);
    let eph_pub = eph.public_bytes();
    h = mix_hash(&h, &eph_pub);
    ck = kdf1(&ck, &eph_pub);

    let mut es = dh_x25519(&ephemeral_secret, remote_pub);
    ck = kdf1(&ck, &es);
    es.zeroize();
    h = mix_hash(&h, &local_static.public_bytes());

    let mut ss = local_static.dh(remote_pub);
    ck = kdf1(&ck, &ss);
    ss.zeroize();

    let mac = *blake3::keyed_hash(&ck, &h).as_bytes();
    let msg = HandshakeInitiation {
        sender_index,
        ephemeral_pub: eph_pub,
        initiator_static_pub: local_static.public_bytes(),
        mac,
    };
    let state = InitiatorHandshake {
        ephemeral_sk: ephemeral_secret,
        chaining_key: ck,
        hash: h,
        sender_index,
        local_static: local_static.clone(),
    };
    (state, msg)
}

/// Responds to a Type 1 `Noise_IKpsk2` initiation performing X25519 `es`, `ss`, `ee`, `se` + PSK.
pub fn respond_handshake(
    local_static: &StaticKeypair,
    ephemeral_secret: [u8; 32],
    expected_initiator_pub: &[u8; 32],
    psk: &[u8; 32],
    responder_index: u32,
    msg: &HandshakeInitiation,
) -> Option<(HandshakeResponse, SessionKeys)> {
    if !ct_eq(&msg.initiator_static_pub, expected_initiator_pub) {
        return None;
    }

    let mut ck = *blake3::hash(CONSTRUCTION).as_bytes();
    let mut h = mix_hash(&ck, IDENTIFIER);
    h = mix_hash(&h, &local_static.public_bytes());
    h = mix_hash(&h, &msg.ephemeral_pub);
    ck = kdf1(&ck, &msg.ephemeral_pub);

    let mut es = local_static.dh(&msg.ephemeral_pub);
    ck = kdf1(&ck, &es);
    es.zeroize();
    h = mix_hash(&h, &msg.initiator_static_pub);

    let mut ss = local_static.dh(&msg.initiator_static_pub);
    ck = kdf1(&ck, &ss);
    ss.zeroize();

    if !ct_eq(blake3::keyed_hash(&ck, &h).as_bytes(), &msg.mac) {
        return None;
    }

    let eph_r = StaticKeypair::from_secret_bytes(ephemeral_secret);
    let eph_r_pub = eph_r.public_bytes();
    h = mix_hash(&h, &eph_r_pub);
    ck = kdf1(&ck, &eph_r_pub);

    let mut ee = dh_x25519(&ephemeral_secret, &msg.ephemeral_pub);
    ck = kdf1(&ck, &ee);
    ee.zeroize();

    let mut se = dh_x25519(&ephemeral_secret, &msg.initiator_static_pub);
    ck = kdf1(&ck, &se);
    se.zeroize();

    let (next_ck, tau, mut k_confirm) = kdf3(&ck, psk);
    ck = next_ck;
    h = mix_hash(&h, &tau);
    let resp_mac = *blake3::keyed_hash(&k_confirm, &h).as_bytes();
    k_confirm.zeroize();

    let (rx_key, tx_key) = kdf2(&ck, &[]);
    ck.zeroize();

    Some((
        HandshakeResponse {
            responder_index,
            receiver_index: msg.sender_index,
            ephemeral_pub: eph_r_pub,
            mac: resp_mac,
        },
        SessionKeys { tx_key, rx_key },
    ))
}

impl InitiatorHandshake {
    /// Consumes Type 2 response, validates PSK-bound transcript MAC, and derives transport keys.
    pub fn consume_response(
        mut self,
        resp: &HandshakeResponse,
        psk: &[u8; 32],
    ) -> Option<SessionKeys> {
        if resp.receiver_index != self.sender_index {
            return None;
        }
        let mut h = mix_hash(&self.hash, &resp.ephemeral_pub);
        let mut ck = kdf1(&self.chaining_key, &resp.ephemeral_pub);

        let mut ee = dh_x25519(&self.ephemeral_sk, &resp.ephemeral_pub);
        ck = kdf1(&ck, &ee);
        ee.zeroize();

        let mut se = self.local_static.dh(&resp.ephemeral_pub);
        ck = kdf1(&ck, &se);
        se.zeroize();

        let (next_ck, tau, mut k_confirm) = kdf3(&ck, psk);
        ck = next_ck;
        h = mix_hash(&h, &tau);
        let expected_mac = *blake3::keyed_hash(&k_confirm, &h).as_bytes();
        k_confirm.zeroize();
        if !ct_eq(&expected_mac, &resp.mac) {
            return None;
        }

        let (tx_key, rx_key) = kdf2(&ck, &[]);
        ck.zeroize();
        self.chaining_key.zeroize();
        Some(SessionKeys { tx_key, rx_key })
    }
}

/// Derives zero-allocation deterministic X25519 Ephemeral+Static `Noise_IKpsk2` transport keys.
pub fn derive_noise_ikpsk2_keys(
    psk: &[u8; 32],
    local_static: &StaticKeypair,
    remote_pub: &[u8; 32],
    session_id: u32,
    now_ns: u64,
) -> SessionKeys {
    let mut eph_seed = blake3::Hasher::new_keyed(psk);
    eph_seed.update(b"sanstun.noise_ikpsk2.ephemeral.v2");
    eph_seed.update(&local_static.public_bytes());
    eph_seed.update(remote_pub);
    eph_seed.update(&session_id.to_le_bytes());
    eph_seed.update(&now_ns.to_le_bytes());
    let mut eph_sk = *eph_seed.finalize().as_bytes();
    let eph = StaticKeypair::from_secret_bytes(eph_sk);

    let mut ck = *blake3::hash(CONSTRUCTION).as_bytes();
    let mut h = mix_hash(&ck, IDENTIFIER);
    h = mix_hash(&h, remote_pub);
    h = mix_hash(&h, &eph.public_bytes());
    ck = kdf1(&ck, &eph.public_bytes());

    let mut es = dh_x25519(&eph_sk, remote_pub);
    ck = kdf1(&ck, &es);
    es.zeroize();
    eph_sk.zeroize();

    let mut ss = local_static.dh(remote_pub);
    ck = kdf1(&ck, &ss);
    ss.zeroize();

    let (next_ck, tau, _) = kdf3(&ck, psk);
    ck = next_ck;
    let _ = mix_hash(&h, &tau);

    let (tx_key, rx_key) = kdf2(&ck, &session_id.to_le_bytes());
    ck.zeroize();
    SessionKeys { tx_key, rx_key }
}

/// Advances a peer handshake to `Established` via X25519 `Noise_IKpsk2` and emits [`KeyTableUpdate`].
pub fn complete_handshake(
    peer_id: u32,
    receiver_index: u32,
    psk: &[u8; 32],
    local_static: &StaticKeypair,
    remote_pub: &[u8; 32],
    now_ns: u64,
) -> (HandshakeState, KeyTableUpdate) {
    let keys = derive_noise_ikpsk2_keys(psk, local_static, remote_pub, receiver_index, now_ns);
    let state = HandshakeState::Established {
        session_id: receiver_index,
        tx_key: keys.tx_key,
        rx_key: keys.rx_key,
        established_at_ns: now_ns,
    };
    let update = KeyTableUpdate::Insert {
        receiver_index,
        peer_id,
        key: keys.tx_key,
    };
    (state, update)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_ikpsk2_x25519_ephemeral_static_exchange_agrees_and_rejects_wrong_psk() {
        let init_static = StaticKeypair::from_secret_bytes([0x11; 32]);
        let resp_static = StaticKeypair::from_secret_bytes([0x22; 32]);
        let psk = [0xA5; 32];

        let (init_st, msg1) =
            initiate_handshake(&init_static, [0x33; 32], &resp_static.public_bytes(), 7);
        let (msg2, resp_keys) = respond_handshake(
            &resp_static,
            [0x44; 32],
            &init_static.public_bytes(),
            &psk,
            9,
            &msg1,
        )
        .expect("responder accepts authentic Type 1");

        let init_keys = init_st
            .consume_response(&msg2, &psk)
            .expect("initiator verifies Type 2");
        assert_eq!(init_keys.tx_key, resp_keys.rx_key);
        assert_eq!(init_keys.rx_key, resp_keys.tx_key);
        assert_ne!(init_keys.tx_key, init_keys.rx_key);

        let (init_st2, msg1_b) =
            initiate_handshake(&init_static, [0x55; 32], &resp_static.public_bytes(), 8);
        let (msg2_b, resp_keys_b) = respond_handshake(
            &resp_static,
            [0x66; 32],
            &init_static.public_bytes(),
            &psk,
            10,
            &msg1_b,
        )
        .unwrap();
        let init_keys_b = init_st2.consume_response(&msg2_b, &psk).unwrap();
        assert_eq!(init_keys_b.tx_key, resp_keys_b.rx_key);
        assert_ne!(init_keys_b.tx_key, init_keys.tx_key);

        let (init_bad, msg1_c) =
            initiate_handshake(&init_static, [0x77; 32], &resp_static.public_bytes(), 11);
        let (msg2_c, _) = respond_handshake(
            &resp_static,
            [0x88; 32],
            &init_static.public_bytes(),
            &psk,
            12,
            &msg1_c,
        )
        .unwrap();
        assert!(init_bad.consume_response(&msg2_c, &[0xFF; 32]).is_none());
    }
}
