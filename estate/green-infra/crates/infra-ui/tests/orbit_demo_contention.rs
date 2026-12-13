#![forbid(unsafe_code)]

use green_reconciler::governor::PressureTier;
use iced::{Point, Rectangle, Size};
use iced_test::Simulator;
use infra_ui::app_tabs::{EnvironmentKind, ServiceAction, current_environment};
use infra_ui::backend::InfraBackend;
use infra_ui::local_backend::LocalSubstrateBackend;
use infra_ui::model::{AppState, CenterTab, Message, UiEffect};
use infra_ui::model_governor::HostPressureSample;
use infra_ui::scene_adapter::snapshot_to_diagram;
use infra_ui::services::DeployedService;
use infra_ui::tokens::ThemeMode;
use infra_ui::view::view_workspace;
use infra_ui::view_graph_hit::{
    CachedHitIndex, CameraGoal, GraphCamera, HitIndexKey, orbit_drag, step_damping,
    zoom_around_cursor,
};
use iso_diagram::layout::compile_layout;
use std::sync::Mutex;

static SIM_LOCK: Mutex<()> = Mutex::new(());

fn build_ui<'a>(state: &'a AppState) -> Simulator<'a, Message> {
    let tokens = infra_ui::tokens::MaterialTokens::static_for_mode(state.theme_mode);
    Simulator::with_size(
        iced::Settings {
            default_font: infra_ui::tokens::FONT_UI,
            ..iced::Settings::default()
        },
        Size::new(1340.0, 840.0),
        view_workspace(state, tokens),
    )
}

#[tokio::test]
async fn default_launch_environments_collapsible_assets_and_right_click_demo() {
    let backend = LocalSubstrateBackend::new("moiric", None);
    let snap = backend.fetch_snapshot().await.expect("moiric snapshot");
    let _guard = SIM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = AppState::from_snapshot(snap);

    assert!(!state.demo_mode);
    assert!(state.sim.is_none());
    assert!(
        !state.animations_enabled,
        "animations disabled by default for 0 Hz raw speed"
    );
    assert_eq!(state.animation_interval_ms(), None);
    assert!(
        !state.assets_expanded,
        "right-rail assets drawer starts collapsed"
    );
    assert_eq!(current_environment(&state), EnvironmentKind::Live);

    {
        let mut ui = build_ui(&state);
        for expected in [
            "ENVIRONMENTS",
            "Live · moiric",
            "Live · host",
            "Testing · sim",
            "APP TABS",
            "◈ Cockpit",
            "Ctrl · WASM",
            "Fabric Studio",
            "▸ ASSETS (26)",
        ] {
            assert!(ui.find(expected).is_ok(), "missing `{expected}`");
        }
        assert!(
            ui.find("campus-ha").is_err(),
            "showcase demos must be hidden by default"
        );
        assert!(
            ui.find("Agent").is_err(),
            "decommissioned Agent must not appear in moiric"
        );
    }

    // Expand right-rail ASSETS drawer cleanly.
    let _ = state.apply_message(Message::ToggleAssetsSection);
    assert!(state.assets_expanded);
    {
        let mut ui = build_ui(&state);
        assert!(ui.find("▾ ASSETS (26)").is_ok());
    }

    // Switch between Live, Host, and Testing environments.
    let _ = state.apply_message(Message::SwitchEnvironment(EnvironmentKind::Testing));
    assert_eq!(current_environment(&state), EnvironmentKind::Testing);
    assert!(state.sim.is_some());

    let _ = state.apply_message(Message::SwitchEnvironment(EnvironmentKind::Host));
    assert_eq!(current_environment(&state), EnvironmentKind::Host);
    assert!(state.apps.open_tabs.contains(&DeployedService::StorageMem));

    let _ = state.apply_message(Message::SwitchEnvironment(EnvironmentKind::Live));
    assert_eq!(current_environment(&state), EnvironmentKind::Live);

    // Right-click opens context menu -> StartFeatureDemo -> progresses -> ExitDemo.
    let _ = state.apply_message(Message::OpenContextMenu {
        x: 420.0,
        y: 310.0,
        target_urn: Some("gcp.vm/node-vcs".into()),
    });
    assert!(state.context_menu.is_some());
    assert_eq!(state.selected_urn, "gcp.vm/node-vcs");
    {
        let mut ui = build_ui(&state);
        assert!(ui.find("Launch Full-Feature Demo").is_ok());
    }

    let _ = state.apply_message(Message::StartFeatureDemo);
    assert!(state.demo_mode);
    for _ in 0..420 {
        let _ = state.apply_message(Message::Tick(100));
        if state.demo_director.chapter() >= 3 {
            break;
        }
    }
    assert!(state.demo_director.chapter() >= 3);
    assert_eq!(
        state.apply_message(Message::ExitDemo),
        UiEffect::RefreshSnapshot
    );
    assert!(!state.demo_mode);
}

#[test]
fn app_tabs_manufactured_uis_and_governor_forwarder_work_end_to_end() {
    let _guard = SIM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = AppState::from_snapshot(infra_ui::mock_backend::edge_cases_snapshot("moiric"));

    // Enable animations momentarily then confirm App Tab suspends background canvas back to 0 Hz.
    let _ = state.apply_message(Message::ToggleAnimations);
    assert_eq!(state.animation_interval_ms(), Some(33));

    let eff = state.apply_message(Message::OpenAppTab(DeployedService::ControlPlane));
    assert!(matches!(
        eff,
        UiEffect::ForwardServiceProbe {
            service: DeployedService::ControlPlane,
            ..
        }
    ));
    assert_eq!(state.apps.active_tab, Some(DeployedService::ControlPlane));
    assert_eq!(
        state.animation_interval_ms(),
        None,
        "open App Tab must pause canvas at 0 Hz"
    );
    {
        let mut ui = build_ui(&state);
        assert!(ui.find("← Cockpit").is_ok());
        assert!(
            ui.find("GOVERNOR UI FORWARDER ROUTES (MODULAR REGISTRY)")
                .is_ok()
        );
        assert!(ui.find("Mint Test Lease").is_ok());
    }

    // Exercise ControlPlane broker action & VCS flush & CI superseding actions.
    let _ = state.apply_message(Message::ServiceAction(ServiceAction::MintTestLease));
    assert_eq!(state.apps.leases.len(), 1);
    assert!(state.apps.leases[0].active);
    let _ = state.apply_message(Message::ServiceAction(ServiceAction::RevokeLatestLease));
    assert!(!state.apps.leases[0].active);

    let _ = state.apply_message(Message::ServiceAction(ServiceAction::DispatchCiPush));
    let _ = state.apply_message(Message::ServiceAction(ServiceAction::DispatchCiPush));
    assert_eq!(state.apps.ci_jobs[0].status, "SUPERSEDED");
    assert_eq!(state.apps.ci_jobs[1].status, "RUNNING");

    let _ = state.apply_message(Message::ServiceAction(ServiceAction::FlushVcsBundle));
    assert_eq!(state.apps.vcs_flushes, 1);

    // Governor Forwarder: cached TTL hit returns UiEffect::None on quick re-open; Critical sheds BG routes.
    let _ = state.apply_message(Message::ServiceApiProbed(
        DeployedService::ControlPlane,
        infra_ui::app_tabs::ServiceProbeResult {
            reachable: true,
            verdict: "LIVE".into(),
            ..Default::default()
        },
    ));
    let eff_cached = state.apply_message(Message::ProbeServiceApi(
        DeployedService::ControlPlane,
        false,
    ));
    assert_eq!(eff_cached, UiEffect::None);

    // Close and return via FocusCockpit.
    let _ = state.apply_message(Message::CloseAppTab(DeployedService::VcsStorage));
    assert!(!state.apps.open_tabs.contains(&DeployedService::VcsStorage));
    let _ = state.apply_message(Message::FocusCockpit);
    assert_eq!(state.apps.active_tab, None);
}

#[test]
fn animations_toggle_and_kernel_pressure_governor_sheds_under_contention() {
    let mut state = AppState::from_snapshot(infra_ui::mock_backend::edge_cases_snapshot("moiric"));
    assert_eq!(state.active_tab, CenterTab::Graph);
    assert_eq!(state.animation_interval_ms(), None);

    let _ = state.apply_message(Message::ToggleAnimations);
    assert_eq!(state.animation_interval_ms(), Some(33));

    let _ = state.apply_message(Message::HostPressureSampled(HostPressureSample {
        mem_used_kib: 64 * 1024,
        mem_limit_kib: 512 * 1024,
        psi_cpu: 200,
        psi_mem: 0,
        psi_io: 0,
    }));
    assert_eq!(state.ui_gov.tier(), PressureTier::Elevated);
    assert_eq!(state.animation_interval_ms(), Some(66));

    let _ = state.apply_message(Message::HostPressureSampled(HostPressureSample {
        mem_used_kib: 64 * 1024,
        mem_limit_kib: 512 * 1024,
        psi_cpu: 400,
        psi_mem: 100,
        psi_io: 0,
    }));
    assert_eq!(state.ui_gov.tier(), PressureTier::High);
    assert_eq!(state.animation_interval_ms(), Some(125));
    assert!(state.ui_gov.low_detail_mode());
    // Constrained tier sheds Background Spot CI probes declaratively!
    assert_eq!(
        state.apply_message(Message::OpenAppTab(DeployedService::Ci)),
        UiEffect::None
    );
    assert_eq!(
        state
            .apps
            .probe_for(DeployedService::Ci)
            .map(|p| p.verdict.as_str()),
        Some("SHED")
    );

    let _ = state.apply_message(Message::HostPressureSampled(HostPressureSample {
        mem_used_kib: 485 * 1024,
        mem_limit_kib: 512 * 1024,
        psi_cpu: 650,
        psi_mem: 250,
        psi_io: 0,
    }));
    assert_eq!(state.ui_gov.tier(), PressureTier::Critical);
    assert_eq!(state.animation_interval_ms(), None);
}

#[tokio::test]
async fn cached_hit_index_and_camera_damping_work_across_orbit_angles() {
    let snap = LocalSubstrateBackend::new("moiric", None)
        .fetch_snapshot()
        .await
        .expect("moiric snapshot");
    let diag = snapshot_to_diagram(&snap.targets, "moiric", ThemeMode::WarmPaper);
    let compiled = compile_layout(&diag);
    let bounds = Rectangle::new(Point::ORIGIN, Size::new(1024.0, 640.0));

    let mut cam = GraphCamera::default();
    for step_yaw in [0.0f32, 1.57, 3.92] {
        cam.yaw = GraphCamera::wrap_yaw(iso_diagram::camera::DEFAULT_YAW + step_yaw);
        let idx = CachedHitIndex::build(
            HitIndexKey {
                layout_fingerprint: 1,
                cam_bits: (
                    cam.pan_x.to_bits(),
                    cam.pan_y.to_bits(),
                    cam.zoom.to_bits(),
                    cam.yaw.to_bits(),
                    cam.pitch.to_bits(),
                ),
                size_bits: (bounds.width.to_bits(), bounds.height.to_bits()),
            },
            &compiled,
            bounds,
            cam,
        );
        let ctrl = compiled
            .nodes
            .iter()
            .find(|n| n.spec.slug == "gcp.vm/node-ctrl")
            .expect("node-ctrl placed");
        let pt = idx
            .projector()
            .project(ctrl.u, ctrl.v, ctrl.height_z * 0.45);
        assert_eq!(idx.hit_test_xy(pt.x, pt.y), Some("gcp.vm/node-ctrl"));
    }

    let mut drag_cam = GraphCamera::default();
    orbit_drag(&mut drag_cam, 120.0, 40.0);
    let mut goal = CameraGoal::from(drag_cam);
    zoom_around_cursor(&mut goal, bounds, Point::new(720.0, 420.0), 1.3);
    assert!((0..80).any(|_| !step_damping(&mut drag_cam, goal, 16)));
}
