//! Pure GGUF v3 4096-byte `O_DIRECT` alignment validator.

use core::fmt;

/// Canonical GGUF file magic (`b"GGUF"`).
pub const GGUF_MAGIC: [u8; 4] = *b"GGUF";

/// GGUF format version 3.
pub const GGUF_V3_VERSION: u32 = 3;

/// Minimum alignment in bytes required for `O_DIRECT` + `io_uring` `ReadFixed`.
pub const MIN_DIRECT_ALIGN_BYTES: u64 = 4096;

/// Parsed GGUF v3 layout header fields relevant to direct I/O alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GgufV3Layout {
    /// Four-byte file magic (`b"GGUF"`).
    pub magic: [u8; 4],
    /// GGUF format version (must be `3`).
    pub version: u32,
    /// `general.alignment` metadata value (must be power-of-two `>= 4096`).
    pub alignment: u64,
    /// Byte offset where tensor data begins in the file.
    pub data_offset: u64,
}

/// Errors returned when validating GGUF v3 4096-byte alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GgufAlignmentError {
    /// Magic prefix does not equal `b"GGUF"`.
    InvalidMagic,
    /// GGUF version is not 3.
    UnsupportedVersion(u32),
    /// Alignment is zero, not a power of two, or smaller than 4096 bytes.
    InvalidAlignment(u64),
    /// Tensor data base offset is not aligned to `alignment` (and 4096 bytes).
    UnalignedDataOffset(u64),
    /// A tensor offset inside the data section is not aligned to `alignment`.
    UnalignedTensorOffset {
        /// Zero-based tensor index.
        index: usize,
        /// Unaligned tensor offset.
        offset: u64,
    },
    /// Tensor offsets are not monotonically non-decreasing.
    NonMonotonicTensorOffset {
        /// Zero-based tensor index.
        index: usize,
        /// Out-of-order offset.
        offset: u64,
    },
}

impl fmt::Display for GgufAlignmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMagic => f.write_str("invalid GGUF magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported GGUF version {v}"),
            Self::InvalidAlignment(a) => write!(f, "invalid GGUF direct-I/O alignment {a}"),
            Self::UnalignedDataOffset(off) => write!(f, "unaligned GGUF data offset {off}"),
            Self::UnalignedTensorOffset { index, offset } => {
                write!(f, "unaligned tensor {index} offset {offset}")
            }
            Self::NonMonotonicTensorOffset { index, offset } => {
                write!(f, "non-monotonic tensor {index} offset {offset}")
            }
        }
    }
}

/// Validates GGUF v3 header alignment and every per-tensor offset in $O(T)$ time.
///
/// Complexity: $O(T)$ time in `tensor_offsets.len()`, $O(1)$ auxiliary space.
pub fn validate_gguf_v3_alignment(
    layout: GgufV3Layout,
    tensor_offsets: &[u64],
) -> Result<usize, GgufAlignmentError> {
    if layout.magic != GGUF_MAGIC {
        return Err(GgufAlignmentError::InvalidMagic);
    }
    if layout.version != GGUF_V3_VERSION {
        return Err(GgufAlignmentError::UnsupportedVersion(layout.version));
    }
    if layout.alignment < MIN_DIRECT_ALIGN_BYTES || !layout.alignment.is_power_of_two() {
        return Err(GgufAlignmentError::InvalidAlignment(layout.alignment));
    }
    if layout.data_offset == 0 || !layout.data_offset.is_multiple_of(layout.alignment) {
        return Err(GgufAlignmentError::UnalignedDataOffset(layout.data_offset));
    }
    let mut prev = 0_u64;
    for (index, &offset) in tensor_offsets.iter().enumerate() {
        if !offset.is_multiple_of(layout.alignment) {
            return Err(GgufAlignmentError::UnalignedTensorOffset { index, offset });
        }
        if offset < prev {
            return Err(GgufAlignmentError::NonMonotonicTensorOffset { index, offset });
        }
        prev = offset;
    }
    Ok(tensor_offsets.len())
}
