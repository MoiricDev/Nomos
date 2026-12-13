//! Environment switcher state (`Live` / `Host` / `Testing`) & vertical Service App Tabs.

use crate::keymap::{CenterTab, UiEffect};
use crate::model::AppState;
use crate::model_governor::pick_default_urn;
use crate::services::DeployedService;
use crate::simulator::SimulationEngine;
use crate::snapshot::{ClusterSnapshot, LogEntry, TargetGroup, TargetSnapshot};
pub use crate::ui_forwarder::ServiceProbeResult;
use crate::ui_forwarder::{GovernorForwardDecision, UiForwarderRegistry};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvironmentKind {
    Live,
    Host,
    Testing,
}

impl EnvironmentKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Live => "Live · moiric",
            Self::Host => "Live · host",
            Self::Testing => "Testing · sim",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Live => "LIVE",
            Self::Host => "HOST",
            Self::Testing => "TEST",
        }
    }
}

pub fn current_environment(state: &AppState) -> EnvironmentKind {
    if state
        .active_scene
        .as_ref()
        .is_some_and(|(s, _)| s == "live-host")
    {
        EnvironmentKind::Host
    } else if state.sim.is_some() || state.demo_mode {
        EnvironmentKind::Testing
    } else {
        EnvironmentKind::Live
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceAction {
    MintTestLease,
    RevokeLatestLease,
    DispatchCiPush,
    FlushVcsBundle,
    VerifySandboxGate,
    CycleRoutePriority(DeployedService),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntheticLease {
    pub id: String,
    pub scope: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntheticCiJob {
    pub job_id: String,
    pub change_id: String,
    pub status: String,
}

#[derive(Debug, Clone, Default)]
pub struct AppTabsState {
    pub forwarder: UiForwarderRegistry,
    pub open_tabs: Vec<DeployedService>,
    pub closed_tabs: Vec<DeployedService>,
    pub active_tab: Option<DeployedService>,
    pub probes: BTreeMap<DeployedService, ServiceProbeResult>,
    pub clock_ms: u64,
    pub leases: Vec<SyntheticLease>,
    pub ci_jobs: Vec<SyntheticCiJob>,
    pub vcs_flushes: u32,
    pub sandbox_checked: bool,
}

impl AppTabsState {
    pub fn for_targets(targets: &[TargetSnapshot]) -> Self {
        let mut st = Self::default();
        st.sync_for_targets(targets);
        st
    }

    pub fn sync_for_targets(&mut self, targets: &[TargetSnapshot]) {
        let available = DeployedService::available_for(targets);
        self.open_tabs = available
            .iter()
            .copied()
            .filter(|s| *s != DeployedService::All && !self.closed_tabs.contains(s))
            .collect();
        if let Some(active) = self.active_tab
            && !available.contains(&active)
        {
            self.active_tab = None;
        }
    }

    pub fn reopenable_tabs(&self, targets: &[TargetSnapshot]) -> Vec<DeployedService> {
        DeployedService::available_for(targets)
            .into_iter()
            .filter(|s| *s != DeployedService::All && !self.open_tabs.contains(s))
            .collect()
    }

    pub fn probe_for(&self, svc: DeployedService) -> Option<&ServiceProbeResult> {
        self.probes.get(&svc)
    }
}

impl AppState {
    pub(crate) fn apply_snapshot_ok(&mut self, snap: ClusterSnapshot) -> UiEffect {
        self.busy_label = None;
        let keep = snap.targets.iter().any(|t| t.urn == self.selected_urn);
        self.snapshot = snap;
        self.bump_topology_rev();
        self.sync_app_tabs();
        if !keep {
            self.selected_urn = pick_default_urn(&self.snapshot.targets);
        }
        self.status_banner = None;
        if self.loaded_runbook.is_none() && !self.selected_urn.is_empty() {
            return UiEffect::LoadRunbook(self.selected_urn.clone());
        }
        UiEffect::None
    }

    pub(crate) fn sync_app_tabs(&mut self) {
        self.apps.sync_for_targets(&self.snapshot.targets);
    }

    pub(crate) fn switch_environment(&mut self, env: EnvironmentKind) -> UiEffect {
        self.apps.closed_tabs.clear();
        self.apps.active_tab = None;
        self.context_menu = None;
        self.confirm = None;
        match env {
            EnvironmentKind::Live => {
                self.active_scene = None;
                self.sim = None;
                self.demo_mode = false;
                self.active_service = DeployedService::All;
                self.active_group = TargetGroup::All;
                self.status_banner = None;
                self.bump_topology_rev();
                self.sync_app_tabs();
                UiEffect::RefreshSnapshot
            }
            EnvironmentKind::Host => {
                let eff = self.switch_scene(Some("live-host".into()));
                self.sync_app_tabs();
                eff
            }
            EnvironmentKind::Testing => {
                self.active_scene = None;
                self.demo_mode = false;
                self.active_service = DeployedService::All;
                self.active_group = TargetGroup::All;
                match SimulationEngine::new(&self.base_project_id) {
                    Ok(eng) => {
                        self.snapshot = eng.to_snapshot();
                        self.sim = Some(eng);
                        self.active_tab = CenterTab::Graph;
                        self.status_banner = None;
                        self.bump_topology_rev();
                        self.sync_app_tabs();
                    }
                    Err(e) => self.status_banner = Some(e),
                }
                UiEffect::None
            }
        }
    }

    pub(crate) fn open_app_tab(&mut self, svc: DeployedService) -> UiEffect {
        if svc == DeployedService::All {
            self.apps.active_tab = None;
            return UiEffect::None;
        }
        self.apps.closed_tabs.retain(|s| *s != svc);
        if !self.apps.open_tabs.contains(&svc) {
            self.apps.open_tabs.push(svc);
        }
        self.apps.active_tab = Some(svc);
        self.active_service = svc;
        self.active_group = TargetGroup::All;
        if let Some(urn) = svc.primary_urn(&self.snapshot.targets) {
            self.selected_urn = urn;
        }
        self.bump_topology_rev();
        self.trigger_governed_forward(svc, false)
    }

    pub(crate) fn close_app_tab(&mut self, svc: DeployedService) -> UiEffect {
        self.apps.open_tabs.retain(|s| *s != svc);
        if !self.apps.closed_tabs.contains(&svc) {
            self.apps.closed_tabs.push(svc);
        }
        if self.apps.active_tab == Some(svc) {
            self.apps.active_tab = None;
            self.active_service = DeployedService::All;
            self.bump_topology_rev();
        }
        UiEffect::None
    }

    pub(crate) fn trigger_governed_forward(
        &mut self,
        svc: DeployedService,
        force: bool,
    ) -> UiEffect {
        self.apps.clock_ms = self
            .apps
            .clock_ms
            .saturating_add(if force { 10_000 } else { 1_000 });
        let now = self.apps.clock_ms;
        let route = self.apps.forwarder.route_for(svc).clone();
        let age = self
            .apps
            .probes
            .get(&svc)
            .map(|p| now.saturating_sub(p.checked_at_ms));
        match self.ui_gov.decide_forward(&route, age, force) {
            GovernorForwardDecision::AllowLive { timeout_ms } => UiEffect::ForwardServiceProbe {
                service: svc,
                timeout_ms,
            },
            GovernorForwardDecision::ServeCached { reason } => {
                if let Some(prev) = self.apps.probes.get_mut(&svc) {
                    prev.verdict = format!("CACHED ({reason})");
                }
                UiEffect::None
            }
            GovernorForwardDecision::ShedToDeclarative { reason } => {
                self.apps.probes.insert(
                    svc,
                    ServiceProbeResult {
                        reachable: false,
                        verdict: "SHED".into(),
                        summary: format!(
                            "Governor shed live probe: {reason} — declarative spec active"
                        ),
                        latency_us: 0,
                        detail_lines: vec![("Route".into(), route.mode.api_uri().to_owned())],
                        checked_at_ms: now,
                    },
                );
                UiEffect::None
            }
        }
    }

    pub(crate) fn apply_probe_result(
        &mut self,
        svc: DeployedService,
        mut res: ServiceProbeResult,
    ) -> UiEffect {
        self.apps.clock_ms = self.apps.clock_ms.saturating_add(500);
        res.checked_at_ms = self.apps.clock_ms;
        self.apps.probes.insert(svc, res);
        UiEffect::None
    }

    pub(crate) fn apply_service_action(&mut self, action: ServiceAction) -> UiEffect {
        match action {
            ServiceAction::MintTestLease => {
                let id = format!("lease-{:03}", self.apps.leases.len() + 1);
                self.apps.leases.push(SyntheticLease {
                    id: id.clone(),
                    scope: "read:workspace".into(),
                    active: true,
                });
                self.push_app_log(
                    "gcp.vm/node-ctrl",
                    "LEASE",
                    &format!("Minted broker lease {id}"),
                );
            }
            ServiceAction::RevokeLatestLease => {
                if let Some(last) = self.apps.leases.iter_mut().rev().find(|l| l.active) {
                    last.active = false;
                    let id = last.id.clone();
                    self.push_app_log(
                        "gcp.vm/node-ctrl",
                        "REVOKE",
                        &format!("Revoked lease {id} -> 401 gate armed"),
                    );
                }
            }
            ServiceAction::DispatchCiPush => {
                for j in &mut self.apps.ci_jobs {
                    if j.change_id == "vvttovwt" && j.status == "RUNNING" {
                        j.status = "SUPERSEDED".into();
                    }
                }
                let job_id = format!("spot-job-{:02}", self.apps.ci_jobs.len() + 1);
                self.apps.ci_jobs.push(SyntheticCiJob {
                    job_id: job_id.clone(),
                    change_id: "vvttovwt".into(),
                    status: "RUNNING".into(),
                });
                self.push_app_log(
                    "gcp.batch/node-ci-runner",
                    "CI",
                    &format!("Dispatched {job_id} for vvttovwt"),
                );
            }
            ServiceAction::FlushVcsBundle => {
                self.apps.vcs_flushes = self.apps.vcs_flushes.saturating_add(1);
                let n = self.apps.vcs_flushes;
                self.push_app_log(
                    "gcp.vm/node-vcs",
                    "FLUSH",
                    &format!("Flushed packed Zstd bundle #{n} (files.list=0)"),
                );
            }
            ServiceAction::VerifySandboxGate => {
                self.apps.sandbox_checked = true;
                self.push_app_log(
                    "agent/sandbox",
                    "BWRAP",
                    "Verified --unshare-all & 0 direct secret access",
                );
            }
            ServiceAction::CycleRoutePriority(svc) => self.apps.forwarder.cycle_priority(svc),
        }
        UiEffect::None
    }

    fn push_app_log(&mut self, urn: &str, level: &str, msg: &str) {
        self.snapshot.logs.insert(
            0,
            LogEntry {
                timestamp: format!("{}ms", self.apps.clock_ms),
                urn: urn.to_owned(),
                level: level.to_owned(),
                message: msg.to_owned(),
            },
        );
    }
}
