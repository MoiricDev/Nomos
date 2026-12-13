#![forbid(unsafe_code)]

use iced::{Settings, Size};
use iced_test::Simulator;
use iced_test::selector::{Candidate, Selector};
use infra_ui::model::{AppState, CenterTab, Message};
use infra_ui::services::DeployedService;
#[cfg(feature = "sim-live")]
use infra_ui::sim_live::SimLiveHarness;
use infra_ui::simulator::SimulationEngine;
use infra_ui::tokens::{FONT_UI, MaterialTokens};
use infra_ui::view::view_workspace;
#[cfg(feature = "sim-live")]
use std::fs;
#[cfg(feature = "sim-live")]
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// `iced_test::Simulator` shares global renderer/font initialization that is not safe to run
/// concurrently across multiple test threads in the same binary.
static SIM_LOCK: Mutex<()> = Mutex::new(());

fn build_sim<'a>(state: &'a AppState, size: Size) -> Simulator<'a, Message> {
    let tokens = MaterialTokens::static_for_mode(state.theme_mode);
    Simulator::with_size(
        Settings {
            default_font: FONT_UI,
            ..Settings::default()
        },
        size,
        view_workspace(state, tokens),
    )
}

fn text_containing(needle: &'static str) -> impl Selector<Output = String> {
    move |candidate: Candidate<'_>| match candidate {
        Candidate::Text { content, .. } if content.contains(needle) => Some(content.to_owned()),
        _ => None,
    }
}

fn click_and_apply(state: &mut AppState, label: &str, size: Size) {
    let msgs: Vec<Message> = {
        let mut ui = build_sim(state, size);
        ui.click(label)
            .unwrap_or_else(|e| panic!("failed to click `{label}`: {e:?}"));
        ui.into_messages().collect()
    };
    for msg in msgs {
        let _ = state.apply_message(msg);
    }
}

fn converged_moiric_state() -> AppState {
    let mut sim = SimulationEngine::new("moiric").expect("sim init");
    for _ in 0..320 {
        sim.tick(100);
        if sim.summary_converged().0 == 26 {
            break;
        }
    }
    assert_eq!(sim.summary_converged(), (26, 26));
    let mut state = AppState::from_snapshot(sim.to_snapshot());
    state.sim = Some(sim);
    state
}

#[test]
fn moiric_left_pane_services_filter_and_dashboard_views() {
    let _guard = SIM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let size = Size::new(1340.0, 840.0);
    let mut state = converged_moiric_state();

    {
        let mut ui = build_sim(&state, size);
        for label in [
            "SERVICES",
            "FabricO11y",
            "WireGuard",
            "Spot CI",
            "VCS & Drive",
            "Control Plane",
        ] {
            assert!(ui.find(label).is_ok(), "missing `{label}` in left pane");
        }
        assert!(
            ui.find("Agent").is_err(),
            "decommissioned Agent service must not appear"
        );
    }

    click_and_apply(&mut state, "FabricO11y", size);
    assert_eq!(state.active_service, DeployedService::FabricO11y);
    assert_eq!(state.selected_urn, "gcp.vm/node-observability");
    assert_eq!(state.visible_targets().len(), 4);

    click_and_apply(&mut state, "2  Overview", size);
    assert_eq!(state.active_tab, CenterTab::Overview);
    {
        let mut ui = build_sim(&state, size);
        assert!(ui.find(text_containing("NODE-OBSERVABILITY")).is_ok());
        assert!(ui.find(text_containing("[fd10:100::4]:17440")).is_ok());
    }

    click_and_apply(&mut state, "VCS & Drive", size);
    assert_eq!(state.active_service, DeployedService::VcsStorage);
    assert_eq!(state.selected_urn, "gcp.vm/node-vcs");
    {
        let mut ui = build_sim(&state, size);
        assert!(ui.find(text_containing("jj-lib")).is_ok());
    }

    click_and_apply(&mut state, "WireGuard", size);
    assert_eq!(state.active_service, DeployedService::WireGuard);
    {
        let mut ui = build_sim(&state, size);
        assert!(ui.find(text_containing("::4")).is_ok());
    }
}

#[cfg(feature = "sim-live")]
fn dump_pair(stem_path: &Path, state: &AppState) {
    let mut ui = build_sim(state, Size::new(1340.0, 840.0));
    let theme = MaterialTokens::for_mode(state.theme_mode).iced_theme(state.theme_mode);
    let snap = ui.snapshot(&theme).expect("headless dashboard preview");
    assert!(
        snap.matches_image(stem_path)
            .expect("write dashboard preview png")
    );
}

#[cfg(feature = "sim-live")]
#[tokio::test]
async fn live_ipv6_proof_verifies_all_four_nodes_including_observability() {
    let harness = SimLiveHarness::default();
    let report = harness.run_live_proof().await.expect("live ipv6 proof");
    assert!(report.bwrap_ok);
    assert!(report.lease_401_ok);
    assert_eq!(report.drive_list_calls, 0);
    assert!(report.obs_records_ingested >= 4);
    assert_eq!(report.obs_canonical_lag, 0);
    assert!(report.obs_origins >= 4);

    if let Some(preview_raw) = std::env::var_os("GREEN_INFRA_DUMP_PREVIEW") {
        let preview = PathBuf::from(preview_raw);
        let parent = preview.parent().unwrap_or_else(|| Path::new("."));
        let _ = fs::create_dir_all(parent);
        let stem = preview
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("sim_preview");
        for suffix in ["moiric_dash", "moiric_o11y", "moiric_agent"] {
            for renderer in ["tiny_skia", "wgpu"] {
                let _ = fs::remove_file(parent.join(format!("{stem}_{suffix}-{renderer}.png")));
            }
        }
        let mut state = converged_moiric_state();
        if let Some(sim) = &mut state.sim {
            sim.apply_live_probe_result(&report);
            state.snapshot = sim.to_snapshot();
        }
        let _ = state.apply_message(Message::SelectTab(CenterTab::Overview));
        dump_pair(&parent.join(format!("{stem}_moiric_dash.png")), &state);

        let _ = state.apply_message(Message::SelectService(DeployedService::FabricO11y));
        dump_pair(&parent.join(format!("{stem}_moiric_o11y.png")), &state);

        let _ = state.apply_message(Message::SelectTab(CenterTab::Graph));
        let _ = state.apply_message(Message::SelectService(DeployedService::VcsStorage));
        dump_pair(&parent.join(format!("{stem}_moiric_agent.png")), &state);
    }
}

#[test]
fn fabric_dashboard_keeps_live_custody_warnings_and_blame_switcher_visible() {
    let _guard = SIM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let size = Size::new(1340.0, 840.0);
    let mut state = converged_moiric_state();
    let mut bundle = fabric_telemetry::mock_fabric_bundle();
    bundle.warnings.push("drift: schema timeout".into());
    state.fabric = Some(bundle);

    if let Some(sim) = &mut state.sim {
        sim.proof.obs_records_ingested = 12;
        sim.proof.obs_origins = 4;
        sim.proof.obs_canonical_lag = 0;
    }

    let _ = state.apply_message(Message::OpenServiceDashboard(DeployedService::FabricO11y));
    {
        let mut ui = build_sim(&state, size);
        assert!(
            ui.find(text_containing("probe 12")).is_ok(),
            "mock probe KPI missing"
        );
        assert!(
            ui.find(text_containing("live 130/130")).is_ok(),
            "live custody KPI missing"
        );
        assert!(
            ui.find(text_containing("COLLECTOR WARNINGS (1)")).is_ok(),
            "warnings missing"
        );
        assert!(
            ui.find(text_containing("drift: schema timeout")).is_ok(),
            "warning text missing"
        );
        for lbl in ["Memory", "CPU", "Swap", "Tmpfs"] {
            assert!(ui.find(lbl).is_ok(), "missing blame switcher `{lbl}`");
        }
    }

    click_and_apply(&mut state, "CPU", size);
    assert_eq!(state.active_blame_resource, "cpu");
    {
        let mut ui = build_sim(&state, size);
        assert!(ui.find(text_containing("CPU BLAME TOP CONSUMERS")).is_ok());
    }
}
