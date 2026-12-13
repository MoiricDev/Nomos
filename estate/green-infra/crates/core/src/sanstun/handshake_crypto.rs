use x25519_dalek::{PublicKey as X25519Public, StaticSecret as X25519Static};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Static X25519 identity keypair zeroized automatically on drop.
#[derive(Clone)]
pub struct StaticKeypair {
    secret: [u8; 32],
    public: [u8; 32],
}

impl Drop for StaticKeypair {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

impl ZeroizeOnDrop for StaticKeypair {}

impl core::fmt::Debug for StaticKeypair {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("StaticKeypair")
            .field("public_prefix", &&self.public[..4])
            .finish_non_exhaustive()
    }
}

impl StaticKeypair {
    /// Derives an X25519 static keypair from raw 32-byte scalar bytes.
    pub fn from_secret_bytes(secret: [u8; 32]) -> Self {
        let sk = X25519Static::from(secret);
        let pk = X25519Public::from(&sk);
        Self {
            secret,
            public: *pk.as_bytes(),
        }
    }

    pub const fn public_bytes(&self) -> [u8; 32] {
        self.public
    }

    pub fn dh(&self, peer_public: &[u8; 32]) -> [u8; 32] {
        dh_x25519(&self.secret, peer_public)
    }
}

pub(crate) fn dh_x25519(sk_bytes: &[u8; 32], peer_pub: &[u8; 32]) -> [u8; 32] {
    let sk = X25519Static::from(*sk_bytes);
    *sk.diffie_hellman(&X25519Public::from(*peer_pub)).as_bytes()
}

pub(crate) fn mix_hash(h: &[u8; 32], data: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(h);
    hasher.update(data);
    *hasher.finalize().as_bytes()
}

pub(crate) fn kdf1(key: &[u8; 32], input: &[u8]) -> [u8; 32] {
    let temp = *blake3::keyed_hash(key, input).as_bytes();
    *blake3::keyed_hash(&temp, &[1u8]).as_bytes()
}

pub(crate) fn kdf2(key: &[u8; 32], input: &[u8]) -> ([u8; 32], [u8; 32]) {
    let temp = *blake3::keyed_hash(key, input).as_bytes();
    let t1 = *blake3::keyed_hash(&temp, &[1u8]).as_bytes();
    let mut b2 = [0u8; 33];
    b2[..32].copy_from_slice(&t1);
    b2[32] = 2u8;
    let t2 = *blake3::keyed_hash(&temp, &b2).as_bytes();
    (t1, t2)
}

pub(crate) fn kdf3(key: &[u8; 32], input: &[u8]) -> ([u8; 32], [u8; 32], [u8; 32]) {
    let temp = *blake3::keyed_hash(key, input).as_bytes();
    let t1 = *blake3::keyed_hash(&temp, &[1u8]).as_bytes();
    let mut b2 = [0u8; 33];
    b2[..32].copy_from_slice(&t1);
    b2[32] = 2u8;
    let t2 = *blake3::keyed_hash(&temp, &b2).as_bytes();
    let mut b3 = [0u8; 33];
    b3[..32].copy_from_slice(&t2);
    b3[32] = 3u8;
    let t3 = *blake3::keyed_hash(&temp, &b3).as_bytes();
    (t1, t2, t3)
}

pub(crate) fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= core::hint::black_box(x ^ y);
    }
    core::hint::black_box(diff) == 0
}
