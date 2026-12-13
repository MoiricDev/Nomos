//! K6 deterministic non-zero 16-byte request identifiers.
//!
//! [`request_id`] derives a 16-byte identifier from a 32-byte [`Digest`] and
//! applies the RFC 4122 version/variant bit layout. This is a truncated
//! digest-derived RFC-4122-formatted identifier rather than a SHA-1 UUIDv5,
//! and is guaranteed never to be all-zeros.

use alloc::string::String;
use core::fmt::Write as _;

use crate::resource::Digest;

/// Derives a deterministic, never-all-zero 16-byte identifier from `seed`.
///
/// Sets RFC 4122 version-5 (`0x50`) and variant-1 (`0x80`) bit positions so
/// callers can format it as a UUID-shaped `?requestId=` query parameter.
/// Because `seed` is an arbitrary 32-byte [`Digest`] rather than a SHA-1 hash,
/// the output is a truncated digest-derived RFC-4122-formatted ID, not a
/// SHA-1 UUIDv5.
///
/// Time: $O(1)$. Auxiliary space: $O(1)$.
pub fn request_id(seed: Digest) -> [u8; 16] {
    let src = seed.as_bytes();
    let mut out = [0u8; 16];
    let mut i = 0;
    while i < 16 {
        out[i] = src[i] ^ src[i + 16];
        i += 1;
    }
    // Setting version 5 and variant 1 bits also guarantees out != [0; 16].
    out[6] = (out[6] & 0x0f) | 0x50;
    out[8] = (out[8] & 0x3f) | 0x80;
    out
}

/// Formats a 16-byte identifier as lowercase `8-4-4-4-12` RFC-4122 hex text.
///
/// Time: $O(1)$. Auxiliary space: $O(1)$ (fixed 36-byte `String`).
pub fn format_uuid_like(bytes: [u8; 16]) -> String {
    let mut out = String::with_capacity(36);
    let _ = write!(
        &mut out,
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    );
    out
}

#[cfg(test)]
mod tests {
    use super::{format_uuid_like, request_id};
    use crate::resource::Digest;

    #[test]
    fn request_id_is_never_all_zeros_and_sets_rfc4122_bits() {
        let zero_seed = Digest::from_bytes([0u8; 32]);
        let id = request_id(zero_seed);
        assert_ne!(id, [0u8; 16]);
        assert_eq!(id[6] & 0xf0, 0x50);
        assert_eq!(id[8] & 0xc0, 0x80);

        let same_halves = Digest::from_bytes([0xab; 32]);
        let id2 = request_id(same_halves);
        assert_ne!(id2, [0u8; 16]);
        assert_eq!(id2[6] & 0xf0, 0x50);
        assert_eq!(id2[8] & 0xc0, 0x80);
    }

    #[test]
    fn request_id_is_deterministic_and_formats_as_uuid_like() {
        let mut bytes = [0u8; 32];
        for (i, slot) in bytes.iter_mut().enumerate() {
            *slot = i as u8;
        }
        let seed = Digest::from_bytes(bytes);
        let id_a = request_id(seed);
        let id_b = request_id(seed);
        assert_eq!(id_a, id_b);

        let formatted = format_uuid_like(id_a);
        assert_eq!(formatted.len(), 36);
        assert_eq!(formatted.as_bytes()[8], b'-');
        assert_eq!(formatted.as_bytes()[13], b'-');
        assert_eq!(formatted.as_bytes()[18], b'-');
        assert_eq!(formatted.as_bytes()[23], b'-');
        assert_eq!(&formatted[14..15], "5");
    }
}
