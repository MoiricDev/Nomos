use crate::model::CenterTab;
use crate::services::DeployedService;
use crate::snapshot::{TargetSnapshot, format_cents};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteAction {
    SelectTarget(String),
    TriggerDiff,
    RequestReconcile,
    ToggleInspector,
    ToggleTheme,
    ToggleProjection,
    ToggleSimMode,
    SimTogglePlay,
    SimInjectDrift,
    SimRunLiveProbe,
    SwitchTab(CenterTab),
    SelectService(DeployedService),
    SwitchScene(Option<String>),
    ExportDsl,
    RefreshFabric,
    ClearFilter,
    Refresh,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteEntry {
    pub kind_tag: &'static str,
    pub label: String,
    pub detail: String,
    pub action: PaletteAction,
}

/// Fuzzy-ranks all cluster targets and workspace commands via `nucleo-matcher`.
pub fn rank_palette_entries(targets: &[TargetSnapshot], query: &str) -> Vec<PaletteEntry> {
    let mut items = Vec::with_capacity(targets.len() + 14);
    for t in targets {
        items.push(PaletteEntry {
            kind_tag: "TARGET",
            label: t.urn.clone(),
            detail: format!("{} · {}", t.status.label(), format_cents(t.monthly_cents)),
            action: PaletteAction::SelectTarget(t.urn.clone()),
        });
    }
    items.extend([
        entry(
            "VIEW",
            "Tab: Visual Graph (1)",
            "Interactive animated topology map",
            PaletteAction::SwitchTab(CenterTab::Graph),
        ),
        entry(
            "VIEW",
            "Tab: Overview (2)",
            "Target specs and honest metrics",
            PaletteAction::SwitchTab(CenterTab::Overview),
        ),
        entry(
            "VIEW",
            "Tab: Runbook & Spec (3)",
            "Rendered Markdown runbook & JSON",
            PaletteAction::SwitchTab(CenterTab::Manifest),
        ),
        entry(
            "VIEW",
            "Tab: Logs (4)",
            "Chronological WAL and live events",
            PaletteAction::SwitchTab(CenterTab::Logs),
        ),
        entry(
            "SIM",
            "Toggle Simulation Mode",
            "Switch between local dry-run & live simulator",
            PaletteAction::ToggleSimMode,
        ),
        entry(
            "SIM",
            "Sim: Play / Pause (Space)",
            "Pause or resume animated FSM simulation",
            PaletteAction::SimTogglePlay,
        ),
        entry(
            "SIM",
            "Sim: Inject Drift",
            "Cascade Merkle-DAG invalidation wave",
            PaletteAction::SimInjectDrift,
        ),
        entry(
            "SIM",
            "Sim: Run Live IPv6 + bwrap Probe",
            "Execute live loopback proof across daemons",
            PaletteAction::SimRunLiveProbe,
        ),
        entry(
            "VIEW",
            "Toggle Theme (Paper / Slate) (t)",
            "Switch astigmatism-safe Paper / Obsidian Slate",
            PaletteAction::ToggleTheme,
        ),
        entry(
            "VIEW",
            "Toggle View: 2.5D Iso / 2D Ortho (v)",
            "Switch between orthographic isometric and 2D schematic views",
            PaletteAction::ToggleProjection,
        ),
        entry(
            "VIEW",
            "Toggle Inspector (Ctrl+I)",
            "Show or hide upstream/downstream DAG panel",
            PaletteAction::ToggleInspector,
        ),
        entry(
            "ACTION",
            "Reconcile selected target",
            "Opens confirmation before mutating",
            PaletteAction::RequestReconcile,
        ),
        entry(
            "ACTION",
            "Diff selected target",
            "Read-only drift inspection",
            PaletteAction::TriggerDiff,
        ),
        entry(
            "ACTION",
            "Clear group filter",
            "Show all cluster targets",
            PaletteAction::ClearFilter,
        ),
        entry(
            "ACTION",
            "Refresh snapshot",
            "Reload topology and WAL state",
            PaletteAction::Refresh,
        ),
        entry(
            "SCENE",
            "Scene: Live Host (FabricO11y)",
            "Switch topology to live FabricO11y host & custody map",
            PaletteAction::SwitchScene(Some("live-host".into())),
        ),
        entry(
            "SCENE",
            "Scene: Campus HA Cluster",
            "Load Edge & Core HA reference topology",
            PaletteAction::SwitchScene(Some("campus-ha".into())),
        ),
        entry(
            "SCENE",
            "Scene: Payment Gateway",
            "Load encrypted checkout & quorum topology",
            PaletteAction::SwitchScene(Some("payment-gateway".into())),
        ),
        entry(
            "SCENE",
            "Scene: 2.5D Asset Library",
            "Preview all 12 hardware sprites",
            PaletteAction::SwitchScene(Some("asset-gallery".into())),
        ),
        entry(
            "SCENE",
            "Scene: Live Cluster Simulation",
            "Return to live green-infra cluster DAG",
            PaletteAction::SwitchScene(None),
        ),
        entry(
            "SERVICE",
            "Service: All Overview",
            "Show all deployed services in cockpit",
            PaletteAction::SelectService(DeployedService::All),
        ),
        entry(
            "SERVICE",
            "Service: Control Plane (node-ctrl)",
            "Focus node-ctrl, external IPv6 & LLM broker",
            PaletteAction::SelectService(DeployedService::ControlPlane),
        ),
        entry(
            "SERVICE",
            "Service: FabricO11y (node-observability)",
            "Focus canonical custody & PSI server :17440",
            PaletteAction::SelectService(DeployedService::FabricO11y),
        ),
        entry(
            "SERVICE",
            "Service: Agent Harness (bwrap)",
            "Focus zero-trust sandbox agent",
            PaletteAction::SelectService(DeployedService::Agent),
        ),
        entry(
            "SERVICE",
            "Service: WireGuard Mesh (wg0)",
            "Focus encrypted fd10:100::/64 peers",
            PaletteAction::SelectService(DeployedService::WireGuard),
        ),
        entry(
            "SERVICE",
            "Service: Spot CI Runner",
            "Focus Cloud Batch Spot e2-standard-4 runner",
            PaletteAction::SelectService(DeployedService::Ci),
        ),
        entry(
            "SERVICE",
            "Service: VCS & Drive Store",
            "Focus node-vcs & 20 TB packed Drive store",
            PaletteAction::SelectService(DeployedService::VcsStorage),
        ),
        entry(
            "ACTION",
            "Export Diagram as Typed Rust DSL",
            "Render iso_diagram! Rust code into Runbook tab",
            PaletteAction::ExportDsl,
        ),
        entry(
            "TELEMETRY",
            "Refresh FabricO11y Telemetry",
            "Poll snapshot, custody, blame, drift & doctor now",
            PaletteAction::RefreshFabric,
        ),
    ]);

    let q = query.trim();
    if q.is_empty() {
        return items;
    }

    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
    let pat = Pattern::parse(q, CaseMatching::Ignore, Normalization::Smart);
    let mut scored: Vec<(u32, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let hay_text = format!("{} {}", item.label, item.detail);
            let mut buf = Vec::new();
            let hay = nucleo_matcher::Utf32Str::new(&hay_text, &mut buf);
            pat.score(hay, &mut matcher).map(|s| (s, idx))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .map(|(_, idx)| items[idx].clone())
        .collect()
}

fn entry(kind_tag: &'static str, label: &str, detail: &str, action: PaletteAction) -> PaletteEntry {
    PaletteEntry {
        kind_tag,
        label: label.into(),
        detail: detail.into(),
        action,
    }
}
