//! Validated Nix store path basenames and Nixbase32 digest checking.

use alloc::format;
use alloc::string::String;
use core::fmt;

/// The 32-character Nixbase32 alphabet (`0123456789abcdfghijklmnpqrsvwxyz`, excluding `e`, `o`, `t`, `u`).
pub const NIXBASE32_ALPHABET: &[u8; 32] = b"0123456789abcdfghijklmnpqrsvwxyz";

/// Canonical Nix store directory prefix.
pub const NIX_STORE_DIR: &str = "/nix/store/";

/// Fixed character length of a Nixbase32 store path digest.
pub const STORE_HASH_LEN: usize = 32;

/// Why a string is not a valid Nix store path or basename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorePathError {
    /// Input string is empty.
    Empty,
    /// Full store path does not start with `/nix/store/`.
    MissingStorePrefix,
    /// Basename contains `/` or a NUL byte.
    ContainsPathSeparator,
    /// Basename does not contain `-` separating the 32-character hash from the name.
    MissingSeparator,
    /// Hash prefix is not 32 characters long.
    InvalidHashLength,
    /// Hash prefix contains a character outside [`NIXBASE32_ALPHABET`].
    InvalidNixbase32Char(char),
    /// Derivation name after `-` is empty.
    EmptyName,
    /// Derivation name is `.` or `..`.
    DotName,
    /// Derivation name contains a character outside `[A-Za-z0-9+._?=-]`.
    InvalidNameChar(char),
}

impl fmt::Display for StorePathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("store path is empty"),
            Self::MissingStorePrefix => f.write_str("store path does not start with `/nix/store/`"),
            Self::ContainsPathSeparator => f.write_str("store basename contains `/` or NUL"),
            Self::MissingSeparator => f.write_str("store basename is missing `-` after hash"),
            Self::InvalidHashLength => f.write_str("store path hash must be 32 characters"),
            Self::InvalidNixbase32Char(c) => {
                write!(f, "store path hash contains invalid Nixbase32 char `{c}`")
            }
            Self::EmptyName => f.write_str("store path derivation name is empty"),
            Self::DotName => f.write_str("store path derivation name cannot be `.` or `..`"),
            Self::InvalidNameChar(c) => {
                write!(f, "store path derivation name contains invalid char `{c}`")
            }
        }
    }
}

/// Returns `true` if `byte` belongs to [`NIXBASE32_ALPHABET`].
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub const fn is_nixbase32_byte(byte: u8) -> bool {
    matches!(
        byte,
        b'0'..=b'9'
            | b'a'..=b'd'
            | b'f'..=b'n'
            | b'p'..=b's'
            | b'v'..=b'z'
    )
}

const fn is_valid_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.' | b'_' | b'?' | b'=')
}

/// A validated Nix store path basename of the form `<32-char-nixbase32>-<name>`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StorePathBasename(String);

impl StorePathBasename {
    /// Validates `basename` as `<32-char-nixbase32>-<name>`.
    ///
    /// Complexity: $O(n)$ time, $O(n)$ auxiliary space, where $n$ is `basename.len()`.
    pub fn new(basename: &str) -> Result<Self, StorePathError> {
        if basename.is_empty() {
            return Err(StorePathError::Empty);
        }
        if basename.contains('/') || basename.contains('\0') {
            return Err(StorePathError::ContainsPathSeparator);
        }
        let Some((hash, name)) = basename.split_once('-') else {
            if basename.len() < STORE_HASH_LEN {
                return Err(StorePathError::InvalidHashLength);
            }
            return Err(StorePathError::MissingSeparator);
        };
        if hash.len() != STORE_HASH_LEN {
            return Err(StorePathError::InvalidHashLength);
        }
        for ch in hash.chars() {
            if !ch.is_ascii() || !is_nixbase32_byte(ch as u8) {
                return Err(StorePathError::InvalidNixbase32Char(ch));
            }
        }
        if name.is_empty() {
            return Err(StorePathError::EmptyName);
        }
        if name == "." || name == ".." {
            return Err(StorePathError::DotName);
        }
        for ch in name.chars() {
            if !ch.is_ascii() || !is_valid_name_byte(ch as u8) {
                return Err(StorePathError::InvalidNameChar(ch));
            }
        }
        Ok(Self(String::from(basename)))
    }

    /// Parses a full `/nix/store/<basename>` path into a [`StorePathBasename`].
    ///
    /// Complexity: $O(n)$ time, $O(n)$ auxiliary space, where $n$ is `path.len()`.
    pub fn from_store_path(path: &str) -> Result<Self, StorePathError> {
        parse_store_path(path)
    }

    /// Returns the validated `<hash>-<name>` basename string.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the 32-character Nixbase32 digest prefix.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn hash(&self) -> &str {
        &self.0[..STORE_HASH_LEN]
    }

    /// Returns the derivation name following `-`.
    ///
    /// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0[STORE_HASH_LEN + 1..]
    }

    /// Formats the canonical `/nix/store/<basename>` path.
    ///
    /// Complexity: $O(n)$ time, $O(n)$ auxiliary space, where $n$ is `self.as_str().len()`.
    #[must_use]
    pub fn canonical_path(&self) -> String {
        format!("{NIX_STORE_DIR}{}", self.0)
    }
}

impl fmt::Display for StorePathBasename {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Parses a full `/nix/store/<basename>` string into a [`StorePathBasename`].
///
/// Complexity: $O(n)$ time, $O(n)$ auxiliary space, where $n$ is `path.len()`.
pub fn parse_store_path(path: &str) -> Result<StorePathBasename, StorePathError> {
    if path.is_empty() {
        return Err(StorePathError::Empty);
    }
    let Some(rest) = path.strip_prefix(NIX_STORE_DIR) else {
        return Err(StorePathError::MissingStorePrefix);
    };
    StorePathBasename::new(rest)
}
