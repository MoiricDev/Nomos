use super::CockpitApp;
use infra_ui::model::{CenterTab, Message};
use infra_ui::services::DeployedService;

/// Attaches the `iced-mcp` inspection/action/fixture bridge when `ICED_MCP=1` is set.
pub(super) fn attach_and_run<P>(app: iced::Application<P>) -> iced::Result
where
    P: iced::Program<State = CockpitApp, Message = Message> + 'static,
{
    if !iced_mcp::enabled() {
        return app.run();
    }

    iced_mcp::attach(app)
        .state(|app: &CockpitApp| {
            let (healthy, total) = app.state.health_summary();
            serde_json::json!({
                "project_id": app.state.snapshot.project_id,
                "source": app.state.snapshot.source_label,
                "selected_urn": app.state.selected_urn,
                "active_tab": format!("{:?}", app.state.active_tab),
                "active_service": app.state.active_service.tag(),
                "active_group": format!("{:?}", app.state.active_group),
                "theme": app.state.theme_mode.label(),
                "projection": app.state.projection.label(),
                "inspector_open": app.state.inspector_open,
                "palette_open": app.state.palette_open,
                "sim_active": app.state.sim.is_some(),
                "sim_playing": app.state.sim.as_ref().is_some_and(|s| s.playing),
                "healthy": healthy,
                "total": total,
                "status_banner": app.state.status_banner,
            })
            .to_string()
        })
        .query(
            "selected_target",
            "Returns metrics and adjacency for the currently selected URN.",
            |app, _| {
                let Some(t) = app.state.selected_target() else {
                    return Ok(serde_json::json!(null));
                };
                Ok(serde_json::json!({
                    "urn": t.urn,
                    "display_name": t.display_name,
                    "kind": t.kind_label,
                    "status": t.status.label(),
                    "generation": t.generation,
                    "latency_ms": t.latency_ms,
                    "drift_count": t.drift_count,
                    "upstream": t.upstream,
                    "downstream": t.downstream,
                }))
            },
        )
        .query(
            "topology_summary",
            "Lists all targets with status and upstream/downstream edge counts.",
            |app, _| {
                let nodes: Vec<_> = app
                    .state
                    .snapshot
                    .targets
                    .iter()
                    .map(|t| {
                        serde_json::json!({
                            "urn": t.urn,
                            "status": t.status.label(),
                            "upstream_len": t.upstream.len(),
                            "downstream_len": t.downstream.len(),
                        })
                    })
                    .collect();
                Ok(serde_json::json!(nodes))
            },
        )
        .query(
            "fabric_telemetry",
            "Returns live FabricO11y host snapshot, custody frontiers, PSI, drift, and doctor health.",
            |app, _| {
                let Some(f) = &app.state.fabric else {
                    return Ok(serde_json::json!({ "online": false }));
                };
                Ok(serde_json::json!({
                    "online": f.online,
                    "source": f.source_desc,
                    "hostname": f.snapshot.as_ref().map(|s| &s.hostname),
                    "cpu_avg10": f.snapshot.as_ref().map(|s| s.psi.cpu_some.avg10),
                    "custody_records": f.custody.as_ref().map(|c| c.records),
                    "canonical_through": f.custody.as_ref().map(|c| c.canonical_through),
                    "drift_warn": f.drift.as_ref().map(|d| d.warn_count),
                    "doctor_healthy": f.doctor.as_ref().map(|d| d.healthy),
                }))
            },
        )
        .action(
            "select_service",
            "Filter cockpit by deployed service. Args: {\"service\": \"all\"|\"ctrl\"|\"fabrico11y\"|\"agent\"|\"wireguard\"|\"ci\"|\"vcs\"}.",
            |args| {
                let raw = args.get("service").and_then(|v| v.as_str()).unwrap_or("");
                DeployedService::from_name(raw)
                    .map(Message::SelectService)
                    .ok_or_else(|| format!("unknown service {raw:?}"))
            },
        )
        .action(
            "select_tab",
            "Switch center tab. Args: {\"tab\": \"graph\"|\"overview\"|\"manifest\"|\"logs\"}.",
            |args| match args.get("tab").and_then(|v| v.as_str()) {
                Some("graph") => Ok(Message::SelectTab(CenterTab::Graph)),
                Some("overview") => Ok(Message::SelectTab(CenterTab::Overview)),
                Some("manifest") | Some("runbook") => Ok(Message::SelectTab(CenterTab::Manifest)),
                Some("logs") => Ok(Message::SelectTab(CenterTab::Logs)),
                other => Err(format!("unknown tab {other:?}")),
            },
        )
        .action(
            "toggle_theme",
            "Toggle between Warm Paper and Obsidian Slate themes.",
            |_| Ok(Message::ToggleTheme),
        )
        .action(
            "toggle_projection",
            "Toggle between 2.5D Isometric and 2D Orthogonal graph views.",
            |_| Ok(Message::ToggleProjection),
        )
        .action(
            "inject_drift",
            "Inject simulated Merkle-DAG drift on the selected target.",
            |_| Ok(Message::SimInjectDrift),
        )
        .fixture(
            "mock-edge-cases",
            "6-target deterministic fixture (60-char URN, all 5 statuses, honest em-dash metrics).",
            |_| Ok(CockpitApp::mock_fixture("moiric")),
        )
        .fixture(
            "simulate",
            "26-node ReconcilerCore live animation fixture (with node-observability).",
            |_| CockpitApp::simulate_fixture("moiric"),
        )
        .run()
}
