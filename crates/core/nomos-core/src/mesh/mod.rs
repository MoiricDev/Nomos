//! Pure `#![no_std]` + `alloc` mesh control-plane domain (ADR 0029).
//!
//! Owns RFC 4193 Unique Local Address (ULA) derivation on
//! `fd4e:6f6d:6f73::/48`, hub-and-spoke WireGuard peer-set compilation,
//! leased on-demand IPv4 bridge state transitions, and deterministic
//! `nftables` / `/etc/hosts` policy rendering.

pub mod address;
pub mod policy;
pub mod topology;

use alloc::string::String;
use core::fmt;

/// Domain errors returned by mesh address and peer-set compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshDomainError {
    /// Two distinct nodes resolved to the same 128-bit ULA IPv6 address.
    AddressCollision {
        /// First node identifier (lexicographically smaller).
        first_node_id: String,
        /// Second node identifier.
        second_node_id: String,
        /// Colliding 128-bit IPv6 address.
        ipv6: [u8; 16],
    },
    /// Two node specifications share the same `node_id`.
    DuplicateNodeId(String),
    /// The requested `local_node_id` does not exist in `MeshCanon`.
    UnknownLocalNode(String),
    /// The `/48` ULA prefix does not begin with `0xfd` as required by RFC 4193.
    InvalidUlaPrefix([u8; 6]),
}

impl fmt::Display for MeshDomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AddressCollision {
                first_node_id,
                second_node_id,
                ipv6,
            } => write!(
                f,
                "ULA address collision between {first_node_id} and {second_node_id} at {}",
                address::format_ipv6(*ipv6)
            ),
            Self::DuplicateNodeId(node_id) => write!(f, "duplicate mesh node id: {node_id}"),
            Self::UnknownLocalNode(node_id) => write!(f, "unknown local mesh node: {node_id}"),
            Self::InvalidUlaPrefix(prefix) => write!(
                f,
                "invalid RFC 4193 ULA /48 prefix {:02x}:{:02x}:{:02x}:.. (first octet must be 0xfd)",
                prefix[0], prefix[1], prefix[2]
            ),
        }
    }
}
