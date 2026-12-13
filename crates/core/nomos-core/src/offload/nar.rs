//! Pure `#![no_std]` Nix binary-cache records, Nixbase32 SHA-256 encoding,
//! and bounded proxy/lease constants.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::nix::narinfo::{NarInfoError, NarInfoFingerprint};
use crate::nix::store_path::{
    NIXBASE32_ALPHABET, STORE_HASH_LEN, StorePathBasename, StorePathError, is_nixbase32_byte,
    parse_store_path,
};

/// Maximum object payload size served or published by the binary-cache proxy (`256 MiB`).
pub const MAX_PROXY_OBJECT_BYTES: u64 = 256 * 1024 * 1024;

/// Maximum TTL in seconds for a read-only GCS binary-cache lease (`15 minutes`).
pub const MAX_CACHE_LEASE_SECS: u64 = 900;

/// Fixed character length of a Nixbase32-encoded SHA-256 digest (`ceil(256 / 5) = 52`).
pub const NIXBASE32_SHA256_LEN: usize = 52;

/// Why a `.narinfo`, `nix-cache-info`, or cache scope record is invalid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NarRecordError {
    /// Store path is missing or invalid.
    InvalidStorePath(StorePathError),
    /// `NarInfoFingerprint` validation failed.
    InvalidFingerprint(NarInfoError),
    /// `URL` field is missing, malformed, or does not match `Compression`.
    InvalidUrl,
    /// `Compression` field is neither `none` nor `zst`.
    UnsupportedCompression,
    /// `FileHash` or `NarHash` is missing or invalid.
    InvalidHash,
    /// `FileSize` or `NarSize` is missing, zero, or not a valid `u64`.
    InvalidSize,
    /// `FileSize` or `NarSize` exceeds [`MAX_PROXY_OBJECT_BYTES`].
    PayloadTooLarge,
    /// `Deriver` basename is invalid.
    InvalidDeriver(StorePathError),
    /// `References` contains an invalid store path basename.
    InvalidReference(StorePathError),
    /// `Sig` line is empty or missing `<key-name>:<base64>`.
    InvalidSignature,
    /// Required `.narinfo` field is missing or duplicated.
    MissingField(&'static str),
    /// Cache lease prefix is invalid or TTL exceeds [`MAX_CACHE_LEASE_SECS`].
    InvalidLeaseScope,
}

impl fmt::Display for NarRecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidStorePath(err) => write!(f, "invalid narinfo store path: {err}"),
            Self::InvalidFingerprint(err) => write!(f, "invalid narinfo fingerprint: {err}"),
            Self::InvalidUrl => f.write_str("invalid narinfo URL"),
            Self::UnsupportedCompression => {
                f.write_str("unsupported narinfo compression (expected `none` or `zst`)")
            }
            Self::InvalidHash => f.write_str("invalid narinfo hash"),
            Self::InvalidSize => f.write_str("invalid narinfo size"),
            Self::PayloadTooLarge => {
                write!(
                    f,
                    "payload exceeds MAX_PROXY_OBJECT_BYTES ({MAX_PROXY_OBJECT_BYTES})"
                )
            }
            Self::InvalidDeriver(err) => write!(f, "invalid narinfo deriver: {err}"),
            Self::InvalidReference(err) => write!(f, "invalid narinfo reference: {err}"),
            Self::InvalidSignature => f.write_str("invalid narinfo signature"),
            Self::MissingField(field) => write!(f, "missing required narinfo field `{field}`"),
            Self::InvalidLeaseScope => f.write_str("invalid cache lease scope or TTL"),
        }
    }
}

/// Supported NAR payload compression modes in `.narinfo` records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NarCompression {
    /// Uncompressed `nix-archive-1` payload (`Compression: none`, `URL: nar/<file>.nar`).
    None,
    /// Zstandard-compressed `nix-archive-1` payload (`Compression: zst`, `URL: nar/<file>.nar.zst`).
    Zstd,
}

impl NarCompression {
    /// Returns the `.narinfo` `Compression:` field value (`"none"` or `"zst"`).
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Zstd => "zst",
        }
    }

    /// Returns the expected NAR filename extension (`".nar"` or `".nar.zst"`).
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::None => ".nar",
            Self::Zstd => ".nar.zst",
        }
    }

    /// Parses a `.narinfo` `Compression:` value (`"none"` or `"zst"`).
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    pub fn parse(raw: &str) -> Result<Self, NarRecordError> {
        match raw.trim() {
            "none" => Ok(Self::None),
            "zst" => Ok(Self::Zstd),
            _ => Err(NarRecordError::UnsupportedCompression),
        }
    }
}

/// Encodes a 256-bit SHA-256 digest into Nix's 52-character little-endian bit-packed Nixbase32.
///
/// Matches `nix-hash --type sha256 --base32` / `nix hash convert --to nix32`.
///
/// Complexity: $O(1)$ time (fixed 52-step loop) and $O(1)$ auxiliary space (`[u8; 52]`).
#[must_use]
pub fn encode_nixbase32_sha256(digest: &[u8; 32]) -> [u8; NIXBASE32_SHA256_LEN] {
    let mut out = [b'0'; NIXBASE32_SHA256_LEN];
    let mut idx = 0usize;
    let mut n = NIXBASE32_SHA256_LEN;
    while n > 0 {
        n -= 1;
        let bit = n * 5;
        let byte_idx = bit / 8;
        let bit_off = bit % 8;
        let lo = u16::from(digest[byte_idx]);
        let hi = if byte_idx + 1 < 32 {
            u16::from(digest[byte_idx + 1])
        } else {
            0
        };
        let word = lo | (hi << 8);
        let char_idx = ((word >> bit_off) & 0x1f) as usize;
        out[idx] = NIXBASE32_ALPHABET[char_idx];
        idx += 1;
    }
    out
}

/// Returns `true` if `hash` is a 32-character Nixbase32 store path hash.
///
/// Complexity: $O(1)$ time (bounded 32-byte scan) and $O(1)$ auxiliary space.
#[must_use]
pub fn is_valid_store_hash_32(hash: &str) -> bool {
    hash.len() == STORE_HASH_LEN && hash.bytes().all(is_nixbase32_byte)
}

/// Returns `true` if `nar_file` is a safe `nar/<name>.nar` or `nar/<name>.nar.zst` filename.
///
/// Complexity: $O(\lvert F \rvert)$ time in filename length $\lvert F \rvert$; $O(1)$ auxiliary space.
#[must_use]
pub fn is_valid_nar_filename(nar_file: &str) -> bool {
    if nar_file.is_empty()
        || nar_file.contains('/')
        || nar_file.contains('\\')
        || nar_file.contains("..")
    {
        return false;
    }
    let Some(stem) = nar_file
        .strip_suffix(".nar.zst")
        .or_else(|| nar_file.strip_suffix(".nar"))
    else {
        return false;
    };
    !stem.is_empty() && stem.bytes().all(is_nixbase32_byte)
}

/// Canonical `nix-cache-info` metadata document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheInfoRecord {
    /// Store directory prefix (default `/nix/store`).
    pub store_dir: String,
    /// Whether clients should query this cache in bulk (`1`).
    pub want_mass_query: bool,
    /// Cache priority (lower is higher priority; default `30`).
    pub priority: u32,
}

impl Default for CacheInfoRecord {
    fn default() -> Self {
        Self {
            store_dir: String::from("/nix/store"),
            want_mass_query: true,
            priority: 30,
        }
    }
}

impl CacheInfoRecord {
    /// Renders the canonical `nix-cache-info` text body.
    ///
    /// Complexity: $O(\lvert S \rvert)$ time and $O(\lvert S \rvert)$ auxiliary space in `store_dir.len()`.
    #[must_use]
    pub fn render(&self) -> String {
        let mass = if self.want_mass_query { 1 } else { 0 };
        format!(
            "StoreDir: {}\nWantMassQuery: {mass}\nPriority: {}\n",
            self.store_dir, self.priority
        )
    }
}

/// Read-only binary-cache lease scope (`ReadOnlyPrefix("nix/")`, `TTL <= 900s`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheTokenScope {
    /// Read-only access restricted to a single object prefix (for example `"nix/"`).
    ReadOnlyPrefix(String),
}

impl CacheTokenScope {
    /// Returns the default read-only `"nix/"` prefix scope.
    ///
    /// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
    #[must_use]
    pub fn nix_read_only() -> Self {
        Self::ReadOnlyPrefix(String::from("nix/"))
    }

    /// Validates the prefix and requested lease TTL against [`MAX_CACHE_LEASE_SECS`].
    ///
    /// Complexity: $O(\lvert P \rvert)$ time in prefix length $\lvert P \rvert$; $O(1)$ auxiliary space.
    pub fn validate(&self, ttl_secs: u64) -> Result<(), NarRecordError> {
        if ttl_secs == 0 || ttl_secs > MAX_CACHE_LEASE_SECS {
            return Err(NarRecordError::InvalidLeaseScope);
        }
        match self {
            Self::ReadOnlyPrefix(prefix) => {
                if prefix.is_empty()
                    || prefix.starts_with('/')
                    || prefix.contains("..")
                    || !prefix.ends_with('/')
                {
                    return Err(NarRecordError::InvalidLeaseScope);
                }
                Ok(())
            }
        }
    }
}

/// Validated Nix binary-cache `.narinfo` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarInfoRecord {
    /// Target store path basename (`<32-char>-<name>`).
    pub store_path: StorePathBasename,
    /// Relative NAR URL (`nar/<filehash>.nar` or `nar/<filehash>.nar.zst`).
    pub url: String,
    /// Payload compression (`none` or `zst`).
    pub compression: NarCompression,
    /// Compressed (or raw if `none`) file digest (`sha256:<52-char-nixbase32>`).
    pub file_hash: String,
    /// Compressed (or raw if `none`) file size in bytes.
    pub file_size: u64,
    /// Uncompressed NAR digest (`sha256:<52-char-nixbase32>`).
    pub nar_hash: String,
    /// Uncompressed NAR size in bytes.
    pub nar_size: u64,
    /// Sorted, deduplicated closure references.
    pub references: Vec<StorePathBasename>,
    /// Optional deriver `.drv` basename.
    pub deriver: Option<StorePathBasename>,
    /// Optional Ed25519 signatures (`<key-name>:<base64>`).
    pub sigs: Vec<String>,
}

impl NarInfoRecord {
    /// Validates all fields and normalizes `references` to sorted, deduplicated order.
    ///
    /// Complexity: $O(r \log r + n)$ time in reference count $r$ and field byte length $n$;
    /// $O(r + n)$ auxiliary space.
    pub fn validate_and_normalize(&mut self) -> Result<(), NarRecordError> {
        if self.file_size == 0 || self.nar_size == 0 {
            return Err(NarRecordError::InvalidSize);
        }
        if self.file_size > MAX_PROXY_OBJECT_BYTES || self.nar_size > MAX_PROXY_OBJECT_BYTES {
            return Err(NarRecordError::PayloadTooLarge);
        }
        if !is_valid_sha256_nix_hash(&self.file_hash) || !is_valid_sha256_nix_hash(&self.nar_hash) {
            return Err(NarRecordError::InvalidHash);
        }
        validate_nar_url(&self.url, self.compression)?;
        for sig in &self.sigs {
            if !is_valid_sig_line(sig) {
                return Err(NarRecordError::InvalidSignature);
            }
        }
        self.references.sort();
        self.references.dedup();
        let _ = self.fingerprint()?;
        Ok(())
    }

    /// Builds the canonical [`NarInfoFingerprint`] for signing and verification.
    ///
    /// Complexity: $O(r \log r + n)$ time and $O(r + n)$ auxiliary space.
    pub fn fingerprint(&self) -> Result<NarInfoFingerprint, NarRecordError> {
        NarInfoFingerprint::new(
            self.store_path.clone(),
            self.nar_hash.clone(),
            self.nar_size,
            self.references.clone(),
        )
        .map_err(NarRecordError::InvalidFingerprint)
    }

    /// Renders the deterministic `.narinfo` text document.
    ///
    /// Complexity: $O(r \log r + n)$ time and $O(r + n)$ auxiliary space in total output bytes $n$.
    #[must_use]
    pub fn render(&self) -> String {
        let mut refs = self.references.clone();
        refs.sort();
        refs.dedup();
        let mut refs_joined = String::new();
        for (idx, r) in refs.iter().enumerate() {
            if idx > 0 {
                refs_joined.push(' ');
            }
            refs_joined.push_str(r.as_str());
        }

        let mut out = format!(
            "StorePath: {}\nURL: {}\nCompression: {}\nFileHash: {}\nFileSize: {}\nNarHash: {}\nNarSize: {}\nReferences: {}\n",
            self.store_path.canonical_path(),
            self.url,
            self.compression.as_str(),
            self.file_hash,
            self.file_size,
            self.nar_hash,
            self.nar_size,
            refs_joined,
        );
        if let Some(deriver) = &self.deriver {
            out.push_str(&format!("Deriver: {}\n", deriver.as_str()));
        }
        for sig in &self.sigs {
            out.push_str(&format!("Sig: {sig}\n"));
        }
        out
    }

    /// Parses and validates a `.narinfo` text document.
    ///
    /// Complexity: $O(r \log r + n)$ time and $O(r + n)$ auxiliary space in input length $n$.
    pub fn parse(raw: &str) -> Result<Self, NarRecordError> {
        let mut store_path: Option<StorePathBasename> = None;
        let mut url: Option<String> = None;
        let mut compression: Option<NarCompression> = None;
        let mut file_hash: Option<String> = None;
        let mut file_size: Option<u64> = None;
        let mut nar_hash: Option<String> = None;
        let mut nar_size: Option<u64> = None;
        let mut references: Vec<StorePathBasename> = Vec::new();
        let mut deriver: Option<StorePathBasename> = None;
        let mut sigs: Vec<String> = Vec::new();

        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some((key, val)) = trimmed.split_once(':') else {
                return Err(NarRecordError::InvalidUrl);
            };
            let val = val.trim();
            match key {
                "StorePath" => {
                    store_path =
                        Some(parse_store_path(val).map_err(NarRecordError::InvalidStorePath)?);
                }
                "URL" => {
                    url = Some(val.to_string());
                }
                "Compression" => {
                    compression = Some(NarCompression::parse(val)?);
                }
                "FileHash" => {
                    file_hash = Some(val.to_string());
                }
                "FileSize" => {
                    file_size = Some(
                        val.parse::<u64>()
                            .map_err(|_| NarRecordError::InvalidSize)?,
                    );
                }
                "NarHash" => {
                    nar_hash = Some(val.to_string());
                }
                "NarSize" => {
                    nar_size = Some(
                        val.parse::<u64>()
                            .map_err(|_| NarRecordError::InvalidSize)?,
                    );
                }
                "References" => {
                    for entry in val.split_whitespace() {
                        let parsed = StorePathBasename::new(entry)
                            .map_err(NarRecordError::InvalidReference)?;
                        references.push(parsed);
                    }
                }
                "Deriver" => {
                    if !val.is_empty() {
                        deriver = Some(
                            StorePathBasename::new(val).map_err(NarRecordError::InvalidDeriver)?,
                        );
                    }
                }
                "Sig" => {
                    sigs.push(val.to_string());
                }
                _ => {}
            }
        }

        let mut record = Self {
            store_path: store_path.ok_or(NarRecordError::MissingField("StorePath"))?,
            url: url.ok_or(NarRecordError::MissingField("URL"))?,
            compression: compression.ok_or(NarRecordError::MissingField("Compression"))?,
            file_hash: file_hash.ok_or(NarRecordError::MissingField("FileHash"))?,
            file_size: file_size.ok_or(NarRecordError::MissingField("FileSize"))?,
            nar_hash: nar_hash.ok_or(NarRecordError::MissingField("NarHash"))?,
            nar_size: nar_size.ok_or(NarRecordError::MissingField("NarSize"))?,
            references,
            deriver,
            sigs,
        };
        record.validate_and_normalize()?;
        Ok(record)
    }
}

fn validate_nar_url(url: &str, compression: NarCompression) -> Result<(), NarRecordError> {
    let Some(rest) = url.strip_prefix("nar/") else {
        return Err(NarRecordError::InvalidUrl);
    };
    if !is_valid_nar_filename(rest) {
        return Err(NarRecordError::InvalidUrl);
    }
    if !rest.ends_with(compression.extension()) {
        return Err(NarRecordError::InvalidUrl);
    }
    Ok(())
}

fn is_valid_sha256_nix_hash(raw: &str) -> bool {
    let Some(digest) = raw.strip_prefix("sha256:") else {
        return false;
    };
    digest.len() == NIXBASE32_SHA256_LEN && digest.bytes().all(is_nixbase32_byte)
}

fn is_valid_sig_line(sig: &str) -> bool {
    let Some((name, b64)) = sig.split_once(':') else {
        return false;
    };
    !name.is_empty()
        && !b64.is_empty()
        && !name.bytes().any(|b| b.is_ascii_whitespace())
        && !b64.bytes().any(|b| b.is_ascii_whitespace())
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    #[test]
    fn encode_nixbase32_matches_empty_sha256_nix_hash() {
        // sha256("") = e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
        let empty_sha256: [u8; 32] = [
            0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f,
            0xb9, 0x24, 0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c, 0xa4, 0x95, 0x99, 0x1b,
            0x78, 0x52, 0xb8, 0x55,
        ];
        let encoded = encode_nixbase32_sha256(&empty_sha256);
        assert_eq!(
            core::str::from_utf8(&encoded).unwrap(),
            "0mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73"
        );
    }

    #[test]
    fn narinfo_record_round_trips_both_compressions() {
        let store_path =
            StorePathBasename::new("00000000000000000000000000000000-hello-1.0").unwrap();
        let ref_a = StorePathBasename::new("11111111111111111111111111111111-glibc").unwrap();
        let hash = "sha256:0mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73".to_string();

        for (compression, ext) in [
            (NarCompression::None, ".nar"),
            (NarCompression::Zstd, ".nar.zst"),
        ] {
            let mut rec = NarInfoRecord {
                store_path: store_path.clone(),
                url: format!("nar/0mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73{ext}"),
                compression,
                file_hash: hash.clone(),
                file_size: 128,
                nar_hash: hash.clone(),
                nar_size: 256,
                references: vec![ref_a.clone(), store_path.clone()],
                deriver: None,
                sigs: vec!["example-cache-1:AAAA".to_string()],
            };
            rec.validate_and_normalize().unwrap();
            let rendered = rec.render();
            let parsed = NarInfoRecord::parse(&rendered).unwrap();
            assert_eq!(parsed, rec);
        }
    }

    #[test]
    fn cache_info_and_scope_validation() {
        let info = CacheInfoRecord::default();
        assert_eq!(
            info.render(),
            "StoreDir: /nix/store\nWantMassQuery: 1\nPriority: 30\n"
        );

        let scope = CacheTokenScope::nix_read_only();
        assert!(scope.validate(MAX_CACHE_LEASE_SECS).is_ok());
        assert_eq!(
            scope.validate(MAX_CACHE_LEASE_SECS + 1),
            Err(NarRecordError::InvalidLeaseScope)
        );
        assert_eq!(scope.validate(0), Err(NarRecordError::InvalidLeaseScope));
    }
}
