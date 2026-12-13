//! Domain-separated canonical SHA-256 hashing primitives.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

/// Canonical encoding version embedded in every domain-separated digest.
pub const CANONICAL_ENCODING_VERSION: u32 = 1;

/// Fixed-width 256-bit SHA-256 content digest.
#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ContentDigest(pub [u8; 32]);

impl ContentDigest {
    /// All-zero sentinel digest for genesis or empty roots.
    pub const ZERO: Self = Self([0u8; 32]);

    /// Construct from raw bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Borrow underlying 32-byte digest.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Encode as lowercase hexadecimal string.
    pub fn to_hex(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for &b in &self.0 {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
        out
    }

    /// Parse a 64-character lowercase hexadecimal digest string.
    pub fn from_hex(hex: &str) -> Result<Self, String> {
        if hex.len() != 64 {
            return Err("digest must be exactly 64 hex characters".into());
        }
        let mut out = [0u8; 32];
        let bytes = hex.as_bytes();
        for i in 0..32 {
            let hi = hex_nibble(bytes[2 * i])?;
            let lo = hex_nibble(bytes[2 * i + 1])?;
            out[i] = (hi << 4) | lo;
        }
        Ok(Self(out))
    }
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        _ => Err("digest must contain only lowercase hex digits".into()),
    }
}

impl fmt::Debug for ContentDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentDigest({})", self.to_hex())
    }
}

impl fmt::Display for ContentDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for ContentDigest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for ContentDigest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::from_hex(&s).map_err(serde::de::Error::custom)
    }
}

/// Trait for fields hashed unambiguously into a `CanonicalHasher`.
pub trait CanonicalEncode {
    fn encode_into(&self, hasher: &mut CanonicalHasher);
}

impl CanonicalEncode for ContentDigest {
    fn encode_into(&self, hasher: &mut CanonicalHasher) {
        hasher.update_raw_fixed(&self.0);
    }
}

impl CanonicalEncode for String {
    fn encode_into(&self, hasher: &mut CanonicalHasher) {
        hasher.update_str(self);
    }
}

impl CanonicalEncode for &str {
    fn encode_into(&self, hasher: &mut CanonicalHasher) {
        hasher.update_str(self);
    }
}

impl CanonicalEncode for u32 {
    fn encode_into(&self, hasher: &mut CanonicalHasher) {
        hasher.update_u32(*self);
    }
}

impl CanonicalEncode for u64 {
    fn encode_into(&self, hasher: &mut CanonicalHasher) {
        hasher.update_u64(*self);
    }
}

/// Unambiguous domain-separated, versioned, length-delimited SHA-256 builder.
pub struct CanonicalHasher {
    inner: Sha256,
}

impl CanonicalHasher {
    /// Start a new digest under an explicit domain tag and encoding version.
    pub fn new(domain_tag: &str, encoding_version: u32) -> Self {
        let mut inner = Sha256::new();
        let tag_bytes = domain_tag.as_bytes();
        inner.update((tag_bytes.len() as u64).to_le_bytes());
        inner.update(tag_bytes);
        inner.update(encoding_version.to_le_bytes());
        Self { inner }
    }

    pub fn update_raw_fixed(&mut self, bytes: &[u8]) {
        self.inner.update(bytes);
    }

    pub fn update_bytes(&mut self, bytes: &[u8]) {
        self.inner.update((bytes.len() as u64).to_le_bytes());
        self.inner.update(bytes);
    }

    pub fn update_str(&mut self, s: &str) {
        self.update_bytes(s.as_bytes());
    }

    pub fn update_bool(&mut self, b: bool) {
        self.inner.update([u8::from(b)]);
    }

    pub fn update_u16(&mut self, v: u16) {
        self.inner.update(v.to_le_bytes());
    }

    pub fn update_u32(&mut self, v: u32) {
        self.inner.update(v.to_le_bytes());
    }

    pub fn update_u64(&mut self, v: u64) {
        self.inner.update(v.to_le_bytes());
    }

    pub fn update_i64(&mut self, v: i64) {
        self.inner.update(v.to_le_bytes());
    }

    pub fn update_digest(&mut self, d: &ContentDigest) {
        self.inner.update(d.0);
    }

    pub fn update_opt<T: CanonicalEncode>(&mut self, opt: &Option<T>) {
        match opt {
            None => self.inner.update([0u8]),
            Some(v) => {
                self.inner.update([1u8]);
                v.encode_into(self);
            }
        }
    }

    pub fn update_slice<T: CanonicalEncode>(&mut self, items: &[T]) {
        self.update_u64(items.len() as u64);
        for item in items {
            item.encode_into(self);
        }
    }

    pub fn update_str_map(&mut self, map: &BTreeMap<String, String>) {
        self.update_u64(map.len() as u64);
        for (k, v) in map {
            self.update_str(k);
            self.update_str(v);
        }
    }

    pub fn update_str_u32_map(&mut self, map: &BTreeMap<String, u32>) {
        self.update_u64(map.len() as u64);
        for (k, v) in map {
            self.update_str(k);
            self.update_u32(*v);
        }
    }

    pub fn update_str_set(&mut self, set: &BTreeSet<String>) {
        self.update_u64(set.len() as u64);
        for item in set {
            self.update_str(item);
        }
    }

    pub fn finish(self) -> ContentDigest {
        let out: [u8; 32] = self.inner.finalize().into();
        ContentDigest(out)
    }
}

/// Serialize a value to compact canonical JSON bytes via `serde_json`.
pub fn canonical_json_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(value)
}

/// Serialize a value to compact canonical JSON string via `serde_json`.
pub fn canonical_json_string<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string(value)
}
