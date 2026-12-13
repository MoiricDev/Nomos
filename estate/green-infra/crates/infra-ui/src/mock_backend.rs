use crate::backend::InfraBackend;
use crate::snapshot::{ClusterSnapshot, LogEntry, TargetGroup, TargetSnapshot, TargetStatus};
use green_reconciler::topology::{MONTHLY_BUDGET_LIMIT_CENTS, ResourceKind};
use std::sync::{Arc, Mutex};

/// Deterministic edge-case fixture backend for visual verification and agent testing.
#[derive(Clone)]
pub struct MockBackend {
    pub project_id: String,
    state: Arc<Mutex<ClusterSnapshot>>,
}

pub const MOCK_LONG_DISPLAY: &str = "prod-eu-west4-edge-ingress-primary-gateway-canary-node-00001";
pub const MOCK_LONG_URN: &str =
    "gcp.vm/prod-eu-west4-edge-ingress-primary-gateway-canary-node-00001";

impl MockBackend {
    pub fn new(project_id: impl Into<String>) -> Self {
        let project = project_id.into();
        let snap = edge_cases_snapshot(&project);
        Self {
            project_id: project,
            state: Arc::new(Mutex::new(snap)),
        }
    }
}

pub fn edge_cases_snapshot(project_id: &str) -> ClusterSnapshot {
    let targets = vec![
        TargetSnapshot {
            urn: MOCK_LONG_URN.into(),
            display_name: MOCK_LONG_DISPLAY.into(),
            kind_label: ResourceKind::ComputeInstance.label().into(),
            group: TargetGroup::from_kind(ResourceKind::ComputeInstance),
            status: TargetStatus::Converged,
            generation: 48,
            spec_hash_short: "a19c40de".into(),
            monthly_cents: 840,
            external_ipv6: true,
            allow_llm_secrets: false,
            iam_roles: vec!["roles/compute.viewer".into()],
            endpoint: None,
            description: "Primary edge ingress stress fixture with unmeasured latency".into(),
            last_apply_ms: Some(420),
            drift_count: Some(0),
            latency_ms: None,
            upstream: vec!["gcp.net/moiric-ipv6-vpc".into()],
            downstream: vec!["wg.peer/node-ctrl".into()],
            manifest_json:
                "{\n  \"urn\": \"gcp.vm/prod-eu-west4-edge-ingress\",\n  \"ipv6_only\": true\n}"
                    .into(),
            runbook_hint: Some("07-substrate-daemons.md".into()),
        },
        TargetSnapshot {
            urn: "wg.peer/node-ctrl".into(),
            display_name: "wg-node-ctrl".into(),
            kind_label: ResourceKind::WireGuardPeer.label().into(),
            group: TargetGroup::from_kind(ResourceKind::WireGuardPeer),
            status: TargetStatus::InFlight,
            generation: 49,
            spec_hash_short: "c802be11".into(),
            monthly_cents: 0,
            external_ipv6: false,
            allow_llm_secrets: true,
            iam_roles: vec!["roles/secretmanager.secretAccessor".into()],
            endpoint: Some("[fd10:100::1]:51820".into()),
            description: "WireGuard control mesh peer actively exchanging handshake".into(),
            last_apply_ms: None,
            drift_count: None,
            latency_ms: Some(14),
            upstream: vec![MOCK_LONG_URN.into()],
            downstream: vec!["gcp.vm/node-vcs".into()],
            manifest_json: "{\n  \"peer\": \"wg.peer/node-ctrl\",\n  \"mtu\": 1372\n}".into(),
            runbook_hint: Some("03-modular-boundary-core-shell.md".into()),
        },
        TargetSnapshot {
            urn: "gcp.net/moiric-ipv6-vpc".into(),
            display_name: "moiric-ipv6-vpc".into(),
            kind_label: ResourceKind::VpcNetwork.label().into(),
            group: TargetGroup::from_kind(ResourceKind::VpcNetwork),
            status: TargetStatus::Planned,
            generation: 1,
            spec_hash_short: "90ef34aa".into(),
            monthly_cents: 0,
            external_ipv6: true,
            allow_llm_secrets: false,
            iam_roles: Vec::new(),
            endpoint: None,
            description: "Planned IPv6-only VPC fabric awaiting generation commit".into(),
            last_apply_ms: None,
            drift_count: None,
            latency_ms: None,
            upstream: Vec::new(),
            downstream: vec![MOCK_LONG_URN.into(), "gcp.sa/ctrl-runtime".into()],
            manifest_json: "{\n  \"vpc\": \"moiric-ipv6-vpc\"\n}".into(),
            runbook_hint: Some("02-four-tier-reconciler-engine.md".into()),
        },
        TargetSnapshot {
            urn: "gcp.vm/node-vcs".into(),
            display_name: "node-vcs".into(),
            kind_label: ResourceKind::ComputeInstance.label().into(),
            group: TargetGroup::from_kind(ResourceKind::ComputeInstance),
            status: TargetStatus::Drifted,
            generation: 47,
            spec_hash_short: "d17f09bc".into(),
            monthly_cents: 620,
            external_ipv6: false,
            allow_llm_secrets: false,
            iam_roles: vec!["roles/storage.objectViewer".into()],
            endpoint: Some("[fd10:100::2]:51820".into()),
            description: "Jujutsu object store with 2 drifted firewall attributes".into(),
            last_apply_ms: Some(910),
            drift_count: Some(2),
            latency_ms: Some(38),
            upstream: vec!["wg.peer/node-ctrl".into()],
            downstream: vec!["gcp.batch/worker-eval".into()],
            manifest_json: "{\n  \"urn\": \"gcp.vm/node-vcs\",\n  \"drift\": 2\n}".into(),
            runbook_hint: Some("06-drive-packed-store.md".into()),
        },
        TargetSnapshot {
            urn: "gcp.batch/worker-eval".into(),
            display_name: "worker-eval".into(),
            kind_label: ResourceKind::BatchJobTemplate.label().into(),
            group: TargetGroup::from_kind(ResourceKind::BatchJobTemplate),
            status: TargetStatus::Poisoned,
            generation: 50,
            spec_hash_short: "f40198ca".into(),
            monthly_cents: 450,
            external_ipv6: false,
            allow_llm_secrets: false,
            iam_roles: Vec::new(),
            endpoint: None,
            description: "Poisoned spot batch worker requiring manual quarantine reset".into(),
            last_apply_ms: Some(1240),
            drift_count: Some(1),
            latency_ms: None,
            upstream: vec!["gcp.vm/node-vcs".into(), "gcp.sa/ctrl-runtime".into()],
            downstream: Vec::new(),
            manifest_json: "{\n  \"urn\": \"gcp.batch/worker-eval\",\n  \"poisoned\": true\n}"
                .into(),
            runbook_hint: Some("07-substrate-daemons.md".into()),
        },
        TargetSnapshot {
            urn: "gcp.sa/ctrl-runtime".into(),
            display_name: "ctrl-runtime".into(),
            kind_label: ResourceKind::ServiceAccount.label().into(),
            group: TargetGroup::from_kind(ResourceKind::ServiceAccount),
            status: TargetStatus::Converged,
            generation: 48,
            spec_hash_short: "11aa22bb".into(),
            monthly_cents: 0,
            external_ipv6: false,
            allow_llm_secrets: false,
            iam_roles: vec!["roles/iam.serviceAccountTokenCreator".into()],
            endpoint: None,
            description: "Least-privilege control plane identity".into(),
            last_apply_ms: Some(185),
            drift_count: Some(0),
            latency_ms: Some(9),
            upstream: vec!["gcp.net/moiric-ipv6-vpc".into()],
            downstream: vec!["gcp.batch/worker-eval".into()],
            manifest_json: "{\n  \"sa\": \"ctrl-runtime\"\n}".into(),
            runbook_hint: Some("01b-iam-impersonation.md".into()),
        },
    ];

    let logs = vec![
        LogEntry {
            timestamp: "gen 50".into(),
            urn: "gcp.batch/worker-eval".into(),
            level: "ERR".into(),
            message: "Max retry budget exhausted; entered Poisoned state".into(),
        },
        LogEntry {
            timestamp: "gen 49".into(),
            urn: "wg.peer/node-ctrl".into(),
            level: "INTENT".into(),
            message: "EnsureWireGuardHandshake RTT 14 ms".into(),
        },
        LogEntry {
            timestamp: "gen 48".into(),
            urn: MOCK_LONG_URN.into(),
            level: "OK".into(),
            message: "Converged on warm-paper IPv6 control plane".into(),
        },
    ];

    ClusterSnapshot {
        project_id: project_id.to_owned(),
        source_label: "mock · edge-cases fixture".into(),
        total_monthly_cents: 1910,
        budget_limit_cents: MONTHLY_BUDGET_LIMIT_CENTS,
        targets,
        logs,
    }
}

pub fn mock_runbook_markdown(urn: &str) -> String {
    format!(
        "# Runbook: {urn}\n\n\
Deterministic mock runbook verifying native paper-themed Markdown rendering.\n\n\
- Status checks never fabricate metrics (`—` means unmeasured).\n\
- Related architecture note: [07-substrate-daemons.md](07-substrate-daemons.md)\n\n\
```bash\n\
cargo run -p infra-ui -- --simulate\n\
```\n"
    )
}

impl InfraBackend for MockBackend {
    async fn fetch_snapshot(&self) -> Result<ClusterSnapshot, String> {
        let guard = self
            .state
            .lock()
            .map_err(|_| "mock lock poisoned".to_owned())?;
        Ok(guard.clone())
    }

    async fn run_diff(&self, urn: String) -> Result<ClusterSnapshot, String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "mock lock poisoned".to_owned())?;
        guard.logs.insert(
            0,
            LogEntry {
                timestamp: "mock".into(),
                urn: urn.clone(),
                level: "INFO".into(),
                message: format!("Mock diff inspected {urn}"),
            },
        );
        Ok(guard.clone())
    }

    async fn run_reconcile(&self, urn: String) -> Result<ClusterSnapshot, String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "mock lock poisoned".to_owned())?;
        if let Some(target) = guard.targets.iter_mut().find(|t| t.urn == urn) {
            target.status = TargetStatus::Converged;
            target.drift_count = Some(0);
            target.last_apply_ms = Some(140);
            target.generation = target.generation.saturating_add(1);
        }
        guard.logs.insert(
            0,
            LogEntry {
                timestamp: "mock".into(),
                urn: urn.clone(),
                level: "OK".into(),
                message: format!("Mock reconcile converged {urn}"),
            },
        );
        Ok(guard.clone())
    }

    async fn load_runbook(&self, urn: String) -> String {
        mock_runbook_markdown(&urn)
    }
}
