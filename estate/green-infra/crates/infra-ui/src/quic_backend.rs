use crate::backend::InfraBackend;
use crate::snapshot::ClusterSnapshot;
use nomos_protocol::{ControlEnvelope, ControlOp};
use nomos_protocol_quic::{
    PinnedIdentity, PinnedQuicConnection, QuicControlNode, parse_sha256_hex,
};
use std::net::{Ipv6Addr, SocketAddrV6};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;

/// Mandatory-mTLS IPv6 QUIC RPC backend backed by `Nomos`'s `nomos-protocol-quic`
/// targeting `node-ctrl` over `quic://[addr]:port?fp=<64-hex-sha256>`.
#[derive(Clone)]
pub struct RemoteQuicBackend {
    pub endpoint: String,
    addr: SocketAddrV6,
    expected_fp_hex: String,
    identity: PinnedIdentity,
    client: Arc<Mutex<Option<(QuicControlNode, PinnedQuicConnection)>>>,
}

impl RemoteQuicBackend {
    pub fn new(endpoint: impl Into<String>) -> Result<Self, String> {
        let identity = PinnedIdentity::generate(&["infra-ui", "localhost", "::1"])
            .map_err(|e| format!("generate client Ed25519 identity: {e}"))?;
        Self::new_with_identity(endpoint, identity)
    }

    pub fn new_with_identity(
        endpoint: impl Into<String>,
        identity: PinnedIdentity,
    ) -> Result<Self, String> {
        let raw = endpoint.into();
        let trimmed = raw.trim().trim_end_matches('/');
        let rest = trimmed
            .strip_prefix("quic://")
            .ok_or_else(|| format!("expected quic:// URL, got {trimmed}"))?;
        let (host_port, query) = rest.split_once('?').unwrap_or((rest, ""));
        let addr: SocketAddrV6 = host_port
            .parse()
            .map_err(|e| format!("invalid IPv6 QUIC SocketAddr `{host_port}`: {e}"))?;
        let expected_fp_hex = parse_required_fp_query(query)?;
        Ok(Self {
            endpoint: trimmed.to_owned(),
            addr,
            expected_fp_hex,
            identity,
            client: Arc::new(Mutex::new(None)),
        })
    }

    /// Returns this cockpit client's SHA-256 certificate pin (lowercase hex).
    pub fn local_fingerprint_hex(&self) -> &str {
        self.identity.fingerprint_hex()
    }

    async fn rpc_snapshot(
        &self,
        op: ControlOp,
        action: &str,
        urn: Option<&str>,
    ) -> Result<ClusterSnapshot, String> {
        let payload_json = match urn {
            Some(u) => serde_json::json!({ "action": action, "urn": u }).to_string(),
            None => serde_json::json!({ "action": action }).to_string(),
        };
        let digest_hex = blake3::hash(payload_json.as_bytes()).to_hex().to_string();
        let env = ControlEnvelope {
            op,
            plan_id: Some(action.to_owned()),
            generation: 0,
            canon_digest_hex: digest_hex,
            payload_json,
        };

        let t0 = Instant::now();
        let mut slot = self.client.lock().await;
        if slot.is_none() {
            let bind = SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 0, 0, 0);
            let node = QuicControlNode::client_ipv6(bind, self.identity.clone())
                .map_err(|e| format!("QUIC client bind: {e}"))?;
            let conn = node
                .connect_ipv6(self.addr, "node-ctrl", &self.expected_fp_hex)
                .await
                .map_err(|e| format!("QUIC mTLS connect {}: {e}", self.addr))?;
            *slot = Some((node, conn));
        }
        let res = slot.as_ref().expect("connected").1.rpc(&env).await;
        let reply = match res {
            Ok(r) => r,
            Err(first_err) => {
                *slot = None;
                let bind = SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 0, 0, 0);
                let node = QuicControlNode::client_ipv6(bind, self.identity.clone())
                    .map_err(|e| format!("QUIC client rebind: {e}"))?;
                let conn = node
                    .connect_ipv6(self.addr, "node-ctrl", &self.expected_fp_hex)
                    .await
                    .map_err(|e| format!("QUIC reconnect ({first_err}): {e}"))?;
                let r = conn.rpc(&env).await.map_err(|e| format!("QUIC RPC: {e}"))?;
                *slot = Some((node, conn));
                r
            }
        };
        if !reply.ok {
            return Err(format!("QUIC control error: {}", reply.message));
        }
        let rtt_ms = t0.elapsed().as_millis().max(1).min(u128::from(u64::MAX)) as u64;
        let mut snap: ClusterSnapshot =
            serde_json::from_str(&reply.payload_json).map_err(|e| e.to_string())?;
        for t in &mut snap.targets {
            if urn.is_some_and(|u| u == t.urn) || t.urn == "gcp.vm/node-ctrl" {
                t.latency_ms.get_or_insert(rtt_ms);
            }
        }
        Ok(snap)
    }
}

impl InfraBackend for RemoteQuicBackend {
    async fn fetch_snapshot(&self) -> Result<ClusterSnapshot, String> {
        self.rpc_snapshot(ControlOp::Status, "snapshot", None).await
    }

    async fn run_diff(&self, urn: String) -> Result<ClusterSnapshot, String> {
        self.rpc_snapshot(ControlOp::SubmitPlan, "diff", Some(&urn))
            .await
    }

    async fn run_reconcile(&self, urn: String) -> Result<ClusterSnapshot, String> {
        self.rpc_snapshot(ControlOp::SubmitPlan, "reconcile", Some(&urn))
            .await
    }

    async fn load_runbook(&self, urn: String) -> String {
        format!(
            "Remote node-ctrl mTLS QUIC target: {urn}\nEndpoint: {}",
            self.endpoint
        )
    }
}

fn parse_required_fp_query(query: &str) -> Result<String, String> {
    for pair in query.split('&').filter(|s| !s.is_empty()) {
        if let Some(hex_str) = pair.strip_prefix("fp=") {
            parse_sha256_hex(hex_str).map_err(|e| format!("invalid QUIC fp= pin: {e}"))?;
            return Ok(hex_str.to_owned());
        }
    }
    Err("mandatory QUIC fp=<64-hex-sha256> certificate pin missing in endpoint URL".into())
}
