//! Deterministic RFC 4193 ULA addressing on `fd4e:6f6d:6f73::/48`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::mesh::MeshDomainError;
use crate::mesh::topology::MeshCanon;
use crate::resource::Digest;

/// Fixed RFC 4193 `/48` ULA prefix for the Nomos control mesh (`fd4e:6f6d:6f73::/48`).
pub const MESH_ULA_PREFIX: [u8; 6] = [0xfd, 0x4e, 0x6f, 0x6d, 0x6f, 0x73];

/// Canonical CIDR string for [`MESH_ULA_PREFIX`].
pub const MESH_ULA_CIDR: &str = "fd4e:6f6d:6f73::/48";

/// A node identifier paired with its derived 128-bit ULA address and canonical text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledAddress {
    /// Node identifier from [`MeshCanon`].
    pub node_id: String,
    /// Derived 128-bit ULA IPv6 address.
    pub ipv6: [u8; 16],
    /// RFC 5952 canonical IPv6 text representation.
    pub ipv6_text: String,
}

/// Derives a deterministic 128-bit RFC 4193 ULA address in `ula_prefix` from
/// `site_id` and `pubkey_digest`:
/// `ula_prefix[0..6] || site_id.to_be_bytes() || pubkey_digest.as_bytes()[0..8]`.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub const fn derive_node_ipv6_in(
    ula_prefix: [u8; 6],
    site_id: u16,
    pubkey_digest: Digest,
) -> [u8; 16] {
    let site = site_id.to_be_bytes();
    let iid = pubkey_digest.as_bytes();
    [
        ula_prefix[0],
        ula_prefix[1],
        ula_prefix[2],
        ula_prefix[3],
        ula_prefix[4],
        ula_prefix[5],
        site[0],
        site[1],
        iid[0],
        iid[1],
        iid[2],
        iid[3],
        iid[4],
        iid[5],
        iid[6],
        iid[7],
    ]
}

/// Derives a deterministic 128-bit RFC 4193 ULA address in [`MESH_ULA_PREFIX`]
/// from `site_id` and `pubkey_digest`.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub const fn derive_node_ipv6(site_id: u16, pubkey_digest: Digest) -> [u8; 16] {
    derive_node_ipv6_in(MESH_ULA_PREFIX, site_id, pubkey_digest)
}

/// Formats a 48-bit ULA prefix into its canonical RFC 5952 `<addr>/48` CIDR string.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn format_ula_cidr(ula_prefix: [u8; 6]) -> String {
    let addr = [
        ula_prefix[0],
        ula_prefix[1],
        ula_prefix[2],
        ula_prefix[3],
        ula_prefix[4],
        ula_prefix[5],
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    format!("{}/48", format_ipv6(addr))
}

/// Formats a 128-bit IPv6 address into RFC 5952 canonical lowercase text.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
#[must_use]
pub fn format_ipv6(addr: [u8; 16]) -> String {
    let hextets = [
        u16::from_be_bytes([addr[0], addr[1]]),
        u16::from_be_bytes([addr[2], addr[3]]),
        u16::from_be_bytes([addr[4], addr[5]]),
        u16::from_be_bytes([addr[6], addr[7]]),
        u16::from_be_bytes([addr[8], addr[9]]),
        u16::from_be_bytes([addr[10], addr[11]]),
        u16::from_be_bytes([addr[12], addr[13]]),
        u16::from_be_bytes([addr[14], addr[15]]),
    ];

    // Find the longest run of >= 2 consecutive zero hextets (leftmost wins ties).
    let mut best_start = 0usize;
    let mut best_len = 0usize;
    let mut cur_start = 0usize;
    let mut cur_len = 0usize;

    for (idx, &val) in hextets.iter().enumerate() {
        if val == 0 {
            if cur_len == 0 {
                cur_start = idx;
            }
            cur_len += 1;
            if cur_len >= 2 && cur_len > best_len {
                best_start = cur_start;
                best_len = cur_len;
            }
        } else {
            cur_len = 0;
        }
    }

    let mut out = String::with_capacity(39);
    let mut i = 0usize;
    while i < 8 {
        if best_len >= 2 && i == best_start {
            out.push_str("::");
            i += best_len;
            continue;
        }
        if i > 0 && !(best_len >= 2 && i == best_start + best_len) {
            out.push(':');
        }
        if let Some(&val) = hextets.get(i) {
            let _ = write!(out, "{val:x}");
        }
        i += 1;
    }
    out
}

/// Compiles and validates all node ULA addresses in `canon`, sorted by `node_id`.
///
/// Rejects duplicate `node_id` entries and any 128-bit IPv6 collision with
/// [`MeshDomainError::AddressCollision`].
///
/// Complexity: $O(\lvert P \rvert \log \lvert P \rvert)$ time, $O(\lvert P \rvert)$ auxiliary space.
pub fn compile_addresses(canon: &MeshCanon) -> Result<Vec<CompiledAddress>, MeshDomainError> {
    let ula_prefix = canon.ula_prefix();
    let nodes = canon.nodes();
    let mut by_id: Vec<(&str, [u8; 16])> = nodes
        .iter()
        .map(|n| {
            (
                n.node_id.as_str(),
                derive_node_ipv6_in(ula_prefix, n.site_id, n.pubkey_digest),
            )
        })
        .collect();

    by_id.sort_by(|a, b| a.0.cmp(b.0));

    for pair in by_id.windows(2) {
        if let [first, second] = pair
            && first.0 == second.0
        {
            return Err(MeshDomainError::DuplicateNodeId(String::from(first.0)));
        }
    }

    let mut by_addr: Vec<([u8; 16], &str)> = by_id.iter().map(|&(id, ip)| (ip, id)).collect();
    by_addr.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));

    for pair in by_addr.windows(2) {
        if let [first, second] = pair
            && first.0 == second.0
        {
            return Err(MeshDomainError::AddressCollision {
                first_node_id: String::from(first.1),
                second_node_id: String::from(second.1),
                ipv6: first.0,
            });
        }
    }

    Ok(by_id
        .into_iter()
        .map(|(id, ipv6)| CompiledAddress {
            node_id: String::from(id),
            ipv6,
            ipv6_text: format_ipv6(ipv6),
        })
        .collect())
}
