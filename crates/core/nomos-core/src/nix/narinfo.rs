//! Deterministic `narinfo` fingerprint builder and parser.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use super::store_path::{StorePathBasename, StorePathError, parse_store_path};

/// Why a `narinfo` fingerprint could not be built or parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NarInfoError {
    /// Fingerprint does not have five semicolon-separated fields.
    InvalidFormat,
    /// Fingerprint version prefix is not `1`.
    UnsupportedVersion,
    /// Store path field is invalid.
    InvalidStorePath(StorePathError),
    /// `nar_hash` field is empty, lacks `:`, or contains delimiters.
    InvalidNarHash,
    /// `nar_size` field is not a valid `u64`.
    InvalidNarSize,
    /// A reference entry is not a valid store path.
    InvalidReference(StorePathError),
}

impl fmt::Display for NarInfoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat => {
                f.write_str("narinfo fingerprint must have 5 `;`-separated fields")
            }
            Self::UnsupportedVersion => f.write_str("narinfo fingerprint version must be `1`"),
            Self::InvalidStorePath(err) => write!(f, "invalid narinfo store path: {err}"),
            Self::InvalidNarHash => f.write_str("invalid narinfo nar_hash"),
            Self::InvalidNarSize => f.write_str("invalid narinfo nar_size"),
            Self::InvalidReference(err) => write!(f, "invalid narinfo reference: {err}"),
        }
    }
}

/// Deterministic Nix `narinfo` fingerprint (`1;<store_path>;<nar_hash>;<nar_size>;<comma_sorted_refs>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarInfoFingerprint {
    store_path: StorePathBasename,
    nar_hash: String,
    nar_size: u64,
    references: Vec<StorePathBasename>,
}

impl NarInfoFingerprint {
    /// Constructs a canonical [`NarInfoFingerprint`] with sorted, deduplicated references.
    ///
    /// Complexity: $O(r \log r + n)$ time, $O(r + n)$ auxiliary space, where $r$ is `references.len()`
    /// and $n$ is `nar_hash.len()`.
    pub fn new(
        store_path: StorePathBasename,
        nar_hash: String,
        nar_size: u64,
        mut references: Vec<StorePathBasename>,
    ) -> Result<Self, NarInfoError> {
        if !is_valid_nar_hash(&nar_hash) {
            return Err(NarInfoError::InvalidNarHash);
        }
        references.sort();
        references.dedup();
        Ok(Self {
            store_path,
            nar_hash,
            nar_size,
            references,
        })
    }

    /// Parses a `1;<store_path>;<nar_hash>;<nar_size>;<comma_sorted_refs>` fingerprint string.
    ///
    /// Complexity: $O(r \log r + n)$ time, $O(r + n)$ auxiliary space, where $n$ is `raw.len()`
    /// and $r$ is the reference count.
    pub fn parse(raw: &str) -> Result<Self, NarInfoError> {
        let mut fields = raw.split(';');
        let version = fields.next().ok_or(NarInfoError::InvalidFormat)?;
        let store_path_raw = fields.next().ok_or(NarInfoError::InvalidFormat)?;
        let nar_hash = fields.next().ok_or(NarInfoError::InvalidFormat)?;
        let nar_size_raw = fields.next().ok_or(NarInfoError::InvalidFormat)?;
        let refs_raw = fields.next().ok_or(NarInfoError::InvalidFormat)?;
        if fields.next().is_some() {
            return Err(NarInfoError::InvalidFormat);
        }
        if version != "1" {
            return Err(NarInfoError::UnsupportedVersion);
        }
        let store_path =
            parse_store_path(store_path_raw).map_err(NarInfoError::InvalidStorePath)?;
        let nar_size = nar_size_raw
            .parse::<u64>()
            .map_err(|_| NarInfoError::InvalidNarSize)?;
        let mut references = Vec::new();
        if !refs_raw.is_empty() {
            for entry in refs_raw.split(',') {
                let parsed = parse_store_path(entry).map_err(NarInfoError::InvalidReference)?;
                references.push(parsed);
            }
        }
        Self::new(store_path, String::from(nar_hash), nar_size, references)
    }

    /// Returns the target store path basename.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn store_path(&self) -> &StorePathBasename {
        &self.store_path
    }

    /// Returns the NAR hash string (for example `sha256:...`).
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn nar_hash(&self) -> &str {
        &self.nar_hash
    }

    /// Returns the uncompressed NAR byte size.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn nar_size(&self) -> u64 {
        self.nar_size
    }

    /// Returns the sorted, deduplicated reference store paths.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn references(&self) -> &[StorePathBasename] {
        &self.references
    }

    /// Formats the canonical `1;<store_path>;<nar_hash>;<nar_size>;<comma_sorted_refs>` fingerprint.
    ///
    /// Complexity: $O(n)$ time, $O(n)$ auxiliary space, where $n$ is total output byte length.
    #[must_use]
    pub fn to_fingerprint_string(&self) -> String {
        let mut refs = String::new();
        for (idx, item) in self.references.iter().enumerate() {
            if idx > 0 {
                refs.push(',');
            }
            refs.push_str(&item.canonical_path());
        }
        format!(
            "1;{};{};{};{}",
            self.store_path.canonical_path(),
            self.nar_hash,
            self.nar_size,
            refs
        )
    }
}

impl fmt::Display for NarInfoFingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_fingerprint_string())
    }
}

fn is_valid_nar_hash(nar_hash: &str) -> bool {
    let Some((algo, digest)) = nar_hash.split_once(':') else {
        return false;
    };
    if algo.is_empty() || digest.is_empty() {
        return false;
    }
    nar_hash
        .bytes()
        .all(|b| b.is_ascii_graphic() && b != b';' && b != b',')
}
