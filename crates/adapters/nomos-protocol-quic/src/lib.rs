//! Ed25519 SPKI/cert SHA-256 pinned mTLS QUIC control-plane adapter for [`nomos_protocol`]
//! ([ADR 0019](../../../docs/adr/0019-wireguard-mesh-and-quic-protocol.md)).

pub mod cert;
pub mod endpoint;
pub mod frame;
pub mod limits;
pub mod session;
pub mod tls;
mod wire;

pub use cert::{
    PinnedIdentity, extract_spki_der, parse_sha256_hex, sha256_der_bytes, sha256_der_hex,
    spki_sha256_bytes, spki_sha256_hex,
};
pub use endpoint::{
    ControlHandler, DEFAULT_MAX_CONCURRENT_STREAMS, DEFAULT_RPC_TIMEOUT, QuicControlNode,
};
pub use frame::{
    MAX_FRAME_BYTES, WireFormat, read_cbor_frame, read_frame_auto, read_json_frame,
    write_cbor_frame, write_frame, write_json_frame,
};
pub use limits::{
    DEFAULT_HANDSHAKE_TIMEOUT, DEFAULT_IDLE_TIMEOUT, DEFAULT_MAX_CONCURRENT_CONNECTIONS,
    DEFAULT_MAX_CONNECTIONS_PER_IP, DEFAULT_MAX_CONNECTIONS_PER_PEER,
    DEFAULT_MAX_PENDING_HANDSHAKES, DEFAULT_QUIC_MAX_BIDI_STREAMS, MAX_DATAGRAM_BYTES,
    extract_peer_spki_sha256,
};
pub use session::PinnedQuicConnection;
pub use tls::{
    PinnedClientVerifier, PinnedServerVerifier, build_client_config, build_server_config,
};
