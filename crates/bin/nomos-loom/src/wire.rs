//! Private serde wire DTOs for `nomos-loom` HTTP telemetry responses.

use nomos_cipher::{SecretsPosture, VtpmPosture};
use nomos_cloud::AuthPosture;
use nomos_mesh::{MeshPosture, PeerTelemetry};
use nomos_protocol::QuicStats;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VtpmPostureDto {
    pub node: String,
    pub has_tpm2: bool,
    pub systemd_creds_available: bool,
    pub libtss2_esys: bool,
    pub libtss2_tcti_device: bool,
    pub detail: String,
}

impl From<VtpmPosture> for VtpmPostureDto {
    fn from(v: VtpmPosture) -> Self {
        Self {
            node: v.node,
            has_tpm2: v.has_tpm2,
            systemd_creds_available: v.systemd_creds_available,
            libtss2_esys: v.libtss2_esys,
            libtss2_tcti_device: v.libtss2_tcti_device,
            detail: v.detail,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SecretsPostureDto {
    pub vault_initialized: bool,
    pub encrypted_entries: usize,
    pub policy_entries: usize,
    pub missing_keys: Vec<String>,
    pub vtpm: Option<VtpmPostureDto>,
}

impl From<SecretsPosture> for SecretsPostureDto {
    fn from(s: SecretsPosture) -> Self {
        Self {
            vault_initialized: s.vault_initialized,
            encrypted_entries: s.encrypted_entries,
            policy_entries: s.policy_entries,
            missing_keys: s.missing_keys,
            vtpm: s.vtpm.map(VtpmPostureDto::from),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeerTelemetryDto {
    pub name: String,
    pub last_handshake_ns: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_packets: u64,
    pub tx_packets: u64,
    pub tampered_drops: u64,
}

impl From<PeerTelemetry> for PeerTelemetryDto {
    fn from(p: PeerTelemetry) -> Self {
        Self {
            name: p.name,
            last_handshake_ns: p.last_handshake_ns,
            rx_bytes: p.rx_bytes,
            tx_bytes: p.tx_bytes,
            rx_packets: p.rx_packets,
            tx_packets: p.tx_packets,
            tampered_drops: p.tampered_drops,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeshPostureDto {
    pub interface: String,
    pub outer_pmtu: u16,
    pub tunnel_mtu: u16,
    pub generation: u64,
    pub active_peers: usize,
    pub peers: Vec<PeerTelemetryDto>,
}

impl From<MeshPosture> for MeshPostureDto {
    fn from(m: MeshPosture) -> Self {
        Self {
            interface: m.interface,
            outer_pmtu: m.outer_pmtu,
            tunnel_mtu: m.tunnel_mtu,
            generation: m.generation,
            active_peers: m.active_peers,
            peers: m.peers.into_iter().map(PeerTelemetryDto::from).collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuicStatsDto {
    pub active_connections: u64,
    pub rpc_calls: u64,
    pub datagrams_sent: u64,
    pub datagrams_received: u64,
    pub auth_rejections: u64,
}

impl From<QuicStats> for QuicStatsDto {
    fn from(q: QuicStats) -> Self {
        Self {
            active_connections: q.active_connections,
            rpc_calls: q.rpc_calls,
            datagrams_sent: q.datagrams_sent,
            datagrams_received: q.datagrams_received,
            auth_rejections: q.auth_rejections,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthPostureDto {
    pub authenticated: bool,
    pub mode: String,
    pub principal_hint: Option<String>,
    pub generation: u64,
    pub detail: String,
}

impl From<AuthPosture> for AuthPostureDto {
    fn from(a: AuthPosture) -> Self {
        Self {
            authenticated: a.authenticated,
            mode: a.mode,
            principal_hint: a.principal_hint,
            generation: a.generation,
            detail: a.detail,
        }
    }
}
