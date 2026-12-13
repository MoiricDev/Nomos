#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod buf_pool;
pub mod descriptors;
pub mod key_table;
pub mod ring;

/// WireGuard transport header size (`[0..16]`).
pub const WG_HEADER_LEN: usize = 16;
/// Inner IPv6 header size (`[16..56]`).
pub const INNER_IPV6_LEN: usize = 40;
/// Inner UDP header size (`[56..64]`).
pub const INNER_UDP_LEN: usize = 8;
/// Combined inner IPv6 + UDP header overhead (`[16..64]`).
pub const INNER_IP_UDP_LEN: usize = INNER_IPV6_LEN + INNER_UDP_LEN;
/// Offset where `quinn-proto` QUIC payload begins.
pub const PAYLOAD_OFFSET: usize = WG_HEADER_LEN + INNER_IP_UDP_LEN;
/// Poly1305 authentication tag tailroom size (`[len-16..len]`).
pub const POLY1305_TAG_LEN: usize = 16;
/// Total tunnel overhead (`16 + 40 + 8 + 16 = 80` bytes).
pub const TUNNEL_OVERHEAD: usize = PAYLOAD_OFFSET + POLY1305_TAG_LEN;

pub use buf_pool::{BufHandle, BufPool, GSO_SUPER_SIZE, MAX_BATCH_SPLIT, SINGLE_SLOT_SIZE};
pub use descriptors::{CipherTask, CoreOutput, DecryptedRx, EcnCodepoint};
pub use key_table::{KeyTableUpdate, PeerId, SessionKey};
pub use ring::{RingBuf, SliceWriter};
