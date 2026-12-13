use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::markdown;
use iced::{Point, Rectangle, Size};
use infra_ui::backend::InfraBackend;
use infra_ui::graph_shapes::{NodeShape, convex_hull};
use infra_ui::local_backend::LocalSubstrateBackend;
use infra_ui::model::{AppState, CenterTab, Message, UiEffect, map_key_event};
use infra_ui::scene_adapter::snapshot_to_diagram;
#[cfg(feature = "sim-live")]
use infra_ui::sim_live::SimLiveHarness;
use infra_ui::sim_types::PulseKind;
use infra_ui::simulator::SimulationEngine;
use infra_ui::snapshot::{
    TargetGroup, TargetStatus, format_cents, format_opt_drift, format_opt_ms,
};
use infra_ui::tokens::ThemeMode;
use infra_ui::view_graph_2d::{Ortho2DTransform, hit_test_2d, node_center_2d};
use infra_ui::view_graph_hit::GraphCamera;
use iso_diagram::layout::compile_layout;

#[test]
fn honest_metrics_render_em_dash_when_unmeasured() {
    assert_eq!(format_opt_ms(None), "—");
    assert_eq!(format_opt_ms(Some(14)), "14 ms");
    assert_eq!(format_opt_drift(None), "—");
    assert_eq!(format_opt_drift(Some(0)), "0 resources");
    assert_eq!(format_cents(3617), "$36.17/mo");
}

#[tokio::test]
async fn local_substrate_backend_loads_moiric_dag_with_honest_defaults_and_reconciles() {
    let backend = LocalSubstrateBackend::new("moiric", None);
    let snap = backend.fetch_snapshot().await.expect("moiric snapshot");
    assert_eq!(snap.project_id, "moiric");
    assert_eq!(snap.targets.len(), 26);
    assert_eq!(snap.total_monthly_cents, 3617);

    let ctrl = snap
        .targets
        .iter()
        .find(|t| t.urn == "gcp.vm/node-ctrl")
        .expect("node-ctrl");
    assert_eq!(ctrl.latency_ms, None);
    assert_eq!(ctrl.last_apply_ms, None);
    assert_eq!(ctrl.upstream.len(), 5);
    assert_eq!(ctrl.downstream, vec!["wg.peer/node-ctrl"]);

    let reconciled = backend
        .run_reconcile("gcp.vm/node-ctrl".into())
        .await
        .expect("reconcile");
    assert!(
        reconciled
            .targets
            .iter()
            .all(|t| t.status == TargetStatus::Converged)
    );
    assert!(!reconciled.logs.is_empty());
}

#[tokio::test]
async fn mvu_warm_paper_default_navigation_fuzzy_palette_and_escape_cascade() {
    let backend = LocalSubstrateBackend::new("moiric", None);
    let snap = backend.fetch_snapshot().await.unwrap();
    let mut state = AppState::from_snapshot(snap);
    assert_eq!(state.selected_urn, "gcp.vm/node-ctrl");
    assert_eq!(state.theme_mode, ThemeMode::WarmPaper);
    assert_eq!(state.active_tab, CenterTab::Graph);

    // `t` toggles between Warm Paper and Obsidian Slate.
    let toggle_t = map_key_event(&state, Key::Character("t".into()), Modifiers::empty()).unwrap();
    state.apply_message(toggle_t);
    assert_eq!(state.theme_mode, ThemeMode::ObsidianSlate);

    // Ctrl+K opens palette; fuzzy search ranks node-vcs first.
    let open = map_key_event(&state, Key::Character("k".into()), Modifiers::CTRL).unwrap();
    assert_eq!(state.apply_message(open), UiEffect::FocusPaletteInput);
    assert!(state.palette_open);

    state.apply_message(Message::PaletteQueryChanged("node-vcs".into()));
    let top = state.palette_entries();
    assert!(!top.is_empty());
    assert!(top[0].label.contains("node-vcs"));

    let exec = map_key_event(&state, Key::Named(Named::Enter), Modifiers::empty()).unwrap();
    state.apply_message(exec);
    assert!(!state.palette_open);
    assert!(state.selected_urn.contains("node-vcs"));

    // Number keys 1..4 switch Graph / Overview / Manifest / Logs.
    let tab3 = map_key_event(&state, Key::Character("3".into()), Modifiers::empty()).unwrap();
    assert!(matches!(
        state.apply_message(tab3),
        UiEffect::LoadRunbook(_)
    ));
    assert_eq!(state.active_tab, CenterTab::Manifest);

    // Enter asks for confirm; Esc cancels confirm; group filter -> Esc clears; Esc exits at root.
    let req = map_key_event(&state, Key::Named(Named::Enter), Modifiers::empty()).unwrap();
    assert_eq!(state.apply_message(req), UiEffect::None);
    assert!(state.confirm.is_some());
    assert_eq!(state.apply_message(Message::EscapePressed), UiEffect::None);
    assert!(state.confirm.is_none());

    state.apply_message(Message::SelectGroup(TargetGroup::Compute));
    assert_eq!(state.apply_message(Message::EscapePressed), UiEffect::None);
    assert_eq!(state.active_group, TargetGroup::All);
    assert_eq!(
        state.apply_message(Message::EscapePressed),
        UiEffect::ExitApp
    );
}

#[tokio::test]
async fn graph_layout_shapes_convex_hull_and_hit_test_are_consistent() {
    let backend = LocalSubstrateBackend::new("moiric", None);
    let snap = backend.fetch_snapshot().await.unwrap();
    let diag = snapshot_to_diagram(&snap.targets, &snap.project_id, ThemeMode::WarmPaper);
    let layout = compile_layout(&diag);
    assert_eq!(layout.nodes.len(), 26);
    assert_eq!(
        NodeShape::from_kind_label("ComputeInstance"),
        NodeShape::Hexagon
    );
    assert_eq!(
        NodeShape::from_kind_label("WireGuardPeer"),
        NodeShape::DoubleRing
    );
    assert_eq!(
        NodeShape::from_kind_label("FirewallRule"),
        NodeShape::Triangle
    );

    let bounds = Rectangle::new(Point::ORIGIN, Size::new(900.0, 560.0));
    let cam = GraphCamera::default();
    let tf = Ortho2DTransform::fit(&layout, bounds, cam);
    let ctrl = layout
        .nodes
        .iter()
        .find(|n| n.spec.slug == "gcp.vm/node-ctrl")
        .unwrap();
    let center = node_center_2d(ctrl, &tf);
    assert_eq!(
        hit_test_2d(&layout, bounds, cam, center),
        Some("gcp.vm/node-ctrl".into())
    );

    let pts: Vec<Point> = layout
        .nodes
        .iter()
        .map(|n| node_center_2d(n, &tf))
        .collect();
    assert!(convex_hull(&pts).len() >= 3);
}

#[test]
fn simulation_engine_converges_26_nodes_and_animates_drift_and_zombie_recovery() {
    let mut sim = SimulationEngine::new("moiric").expect("sim init");
    assert_eq!(sim.summary_converged(), (0, 26));
    assert!(
        sim.rtt_history.is_empty(),
        "RTT must stay empty before real probe"
    );

    for _ in 0..320 {
        sim.tick(100);
        if sim.summary_converged().0 == 26 {
            break;
        }
    }
    assert_eq!(sim.summary_converged(), (26, 26));
    assert!(sim.wal_fsyncs > 0);

    sim.inject_drift("gcp.vpc/green-infra-vpc");
    assert!(sim.summary_converged().0 < 26);
    assert!(sim.pulses.iter().any(|p| p.kind == PulseKind::DriftWave));

    for _ in 0..320 {
        sim.tick(100);
        if sim.summary_converged().0 == 26 {
            break;
        }
    }
    assert_eq!(sim.summary_converged(), (26, 26));

    // Arm timeout + Suspect -> InspectByIdempotencyKey zombie recovery.
    sim.inject_fault_and_zombie("gcp.vm/node-ctrl");
    for _ in 0..320 {
        sim.tick(100);
        if sim.summary_converged().0 == 26 {
            break;
        }
    }
    assert_eq!(sim.summary_converged(), (26, 26));
}

#[cfg(feature = "sim-live")]
#[tokio::test]
async fn live_ipv6_sim_probe_runs_bwrap_drive_bundler_and_lease_revocation() {
    let harness = SimLiveHarness::default();
    let report = harness.run_live_proof().await.expect("live probe succeeds");
    assert!(report.rtt_ms >= 1);
    assert_eq!(report.packed_blobs, 1);
    assert_eq!(report.spot_superseded, 1);
    assert!(report.bwrap_ok);
    assert!(report.lease_401_ok);
    assert_eq!(report.drive_list_calls, 0);

    let mut sim = SimulationEngine::new("moiric").unwrap();
    sim.apply_live_probe_result(&report);
    let snap = sim.to_snapshot();
    let ctrl = snap
        .targets
        .iter()
        .find(|t| t.urn == "gcp.vm/node-ctrl")
        .unwrap();
    assert_eq!(ctrl.latency_ms, Some(report.rtt_ms));
    assert!(sim.pulses.iter().any(|p| p.kind == PulseKind::Traffic));
}

#[tokio::test]
async fn native_markdown_parses_local_runbooks_and_blocks_path_traversal() {
    let backend = LocalSubstrateBackend::new("moiric", None);
    let md = backend.load_runbook("gcp.vm/node-ctrl".into()).await;
    let items: Vec<markdown::Item> = markdown::parse(&md).collect();
    assert!(!items.is_empty());

    // Traversal outside docs/ must be rejected safely.
    let err = backend.load_runbook_uri("../../Cargo.toml").await;
    assert!(err.is_err());
}

#[test]
fn idle_sim_ticks_preserve_topology_rev_and_blame_history_effects_fire_lazily() {
    let mut state = AppState::new_simulated("moiric").expect("sim state");
    for _ in 0..320 {
        let _ = state.apply_message(Message::Tick(100));
        if state.sim.as_ref().unwrap().summary_converged().0 == 26 {
            break;
        }
    }
    assert_eq!(state.sim.as_ref().unwrap().summary_converged(), (26, 26));

    // Steady-state pulse ticks must NOT regenerate snapshot or bump topology_rev, and settle to 0 Hz.
    let rev_before = state.topology_rev;
    for _ in 0..45 {
        let _ = state.apply_message(Message::Tick(33));
    }
    assert_eq!(
        state.topology_rev, rev_before,
        "idle ticks must not rebuild snapshot"
    );
    assert!(
        !state.is_animating(),
        "settled simulation must stop animating at 0 Hz"
    );
    assert_eq!(state.animation_interval_ms(), None);

    // Injecting drift mutates reconciler state and bumps topology_rev.
    let _ = state.apply_message(Message::SimInjectDrift);
    assert!(state.topology_rev > rev_before);
    assert!(state.is_animating(), "active drift pulses should animate");
    // Unfocusing or switching off Graph tab immediately drops animation to 0 Hz.
    let _ = state.apply_message(Message::WindowFocused(false));
    assert!(!state.is_animating());
    assert_eq!(state.animation_interval_ms(), None);
    let _ = state.apply_message(Message::WindowFocused(true));
    let _ = state.apply_message(Message::SelectTab(CenterTab::Overview));
    assert!(!state.is_animating());
    let _ = state.apply_message(Message::SelectTab(CenterTab::Graph));

    // Selecting FabricO11y triggers lazy history fetch once, then only LoadRunbook.
    let eff1 = state.apply_message(Message::SelectService(
        infra_ui::services::DeployedService::FabricO11y,
    ));
    assert!(matches!(eff1, UiEffect::LoadRunbookAndFabricHistory(_)));
    let eff2 = state.apply_message(Message::SelectService(
        infra_ui::services::DeployedService::FabricO11y,
    ));
    assert!(matches!(eff2, UiEffect::LoadRunbook(_)));

    // Blame resource switcher emits FetchFabricBlame.
    assert_eq!(
        state.apply_message(Message::SelectBlameResource("cpu".into())),
        UiEffect::FetchFabricBlame("cpu".into())
    );
    assert_eq!(state.active_blame_resource, "cpu");

    // Toggling theme on live-host propagates ObsidianSlate to active_scene diagram.
    let _ = state.apply_message(Message::SwitchScene(Some("live-host".into())));
    let _ = state.apply_message(Message::ToggleTheme);
    assert_eq!(
        state.active_scene.as_ref().map(|(_, d)| d.theme),
        Some(iso_diagram::model::ThemePreset::ObsidianSlate)
    );
}

#[cfg(feature = "sim-live")]
#[tokio::test]
async fn sim_live_harness_drop_removes_temp_dir() {
    let dir = {
        let harness = SimLiveHarness::default();
        let report = harness.run_live_proof().await.expect("live proof");
        assert!(report.rtt_ms >= 1);
        let d = harness.root_dir().expect("harness root dir").to_path_buf();
        assert!(d.exists(), "temp dir should exist while harness is alive");
        d
    };
    assert!(
        !dir.exists(),
        "SimLiveHarness::drop must remove {}",
        dir.display()
    );
}
