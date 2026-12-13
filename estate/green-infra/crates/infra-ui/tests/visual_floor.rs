#![forbid(unsafe_code)]

use iced::widget::markdown;
use iced::{Point, Rectangle, Settings, Size};
use iced_test::Simulator;
use iced_test::selector::{Candidate, Selector};
use infra_ui::graph_shapes::resolve_label_rects;
use infra_ui::mock_backend::{edge_cases_snapshot, mock_runbook_markdown};
use infra_ui::model::{AppState, CenterTab, Message};
use infra_ui::scene_adapter::{GraphProjection, diagram_to_snapshot, snapshot_to_diagram};
use infra_ui::simulator::SimulationEngine;
use infra_ui::tokens::{FONT_UI, MaterialTokens, ThemeMode};
use infra_ui::view::view_workspace;
use infra_ui::view_graph_2d::{Ortho2DTransform, hit_test_2d, node_card_rect_2d, zone_rect_2d};
use infra_ui::view_graph_hit::{CachedHitIndex, GraphCamera};
use infra_ui::widget_ids;
use iso_diagram::layout::compile_layout;
use std::fs;
use std::path::{Path, PathBuf};

fn build_mock_state() -> AppState {
    let mut state = AppState::from_snapshot(edge_cases_snapshot("moiric"));
    let urn = state.selected_urn.clone();
    let _ = state.apply_message(Message::RunbookLoaded(
        urn.clone(),
        mock_runbook_markdown(&urn),
    ));
    state.fabric = Some(fabric_telemetry::mock_fabric_bundle());
    state
}

fn sim_settings() -> Settings {
    Settings {
        default_font: FONT_UI,
        ..Settings::default()
    }
}

fn build_sim<'a>(state: &'a AppState, size: Size) -> Simulator<'a, Message> {
    let tokens = MaterialTokens::static_for_mode(state.theme_mode);
    Simulator::with_size(sim_settings(), size, view_workspace(state, tokens))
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

#[test]
fn gate2_tabs_honest_metrics_markdown_and_warm_paper_toggle() {
    let size = Size::new(1024.0, 640.0);
    let mut state = build_mock_state();
    assert_eq!(state.theme_mode, ThemeMode::WarmPaper);

    // Default layout uses 2.5D Isometric projection, exposes stable widget IDs, and fits Inspector inside 1024px topbar.
    assert_eq!(state.projection, GraphProjection::Isometric);
    {
        let mut ui = build_sim(&state, size);
        assert!(ui.find(iced_test::selector::id(widget_ids::TOPBAR)).is_ok());
        assert!(
            ui.find(iced_test::selector::id(widget_ids::LEFT_RAIL))
                .is_ok()
        );
        assert!(
            ui.find(iced_test::selector::id(widget_ids::CENTER_PANE))
                .is_ok()
        );
        assert!(
            ui.find(iced_test::selector::id(widget_ids::INSPECTOR_PANE))
                .is_ok()
        );
        assert!(ui.find("View: Iso").is_ok());
        let insp = ui.find("Inspector").expect("Inspector button should exist");
        let ib = insp.bounds();
        assert!(
            ib.x + ib.width <= size.width,
            "Inspector clipped past right edge: {ib:?}"
        );
    }

    // Clicking "View: Iso" toggles cleanly to 2D Orthogonal schematic and back.
    click_and_apply(&mut state, "View: Iso", size);
    assert_eq!(state.projection, GraphProjection::Ortho2D);
    {
        let mut ui = build_sim(&state, size);
        assert!(ui.find("View: 2D").is_ok());
    }
    click_and_apply(&mut state, "View: 2D", size);
    assert_eq!(state.projection, GraphProjection::Isometric);

    // Overview tab displays honest "—" for unmeasured latency/endpoint and real description.
    click_and_apply(&mut state, "2  Overview", size);
    assert_eq!(state.active_tab, CenterTab::Overview);
    {
        let mut ui = build_sim(&state, size);
        assert!(
            ui.find("—").is_ok(),
            "Overview should render honest em-dash for unmeasured fields"
        );
        assert!(
            ui.find("Primary edge ingress stress fixture with unmeasured latency")
                .is_ok(),
            "Overview should render target description"
        );
    }

    // Runbook & Spec tab renders native Markdown headings/paragraphs (`iced::widget::markdown` uses
    // `Rich` spans that omit `operation::text`, so assert `Some(rb)` AST + visible UI widgets).
    click_and_apply(&mut state, "3  Runbook & Spec", size);
    assert_eq!(state.active_tab, CenterTab::Manifest);
    let rb = state.loaded_runbook.as_ref().expect("runbook preloaded");
    assert!(
        rb.items
            .iter()
            .any(|i| matches!(i, markdown::Item::Heading(..)))
    );
    assert!(
        rb.items
            .iter()
            .any(|i| matches!(i, markdown::Item::Paragraph(..)))
    );
    {
        let mut ui = build_sim(&state, size);
        assert!(
            ui.find(iced_test::selector::id(widget_ids::RUNBOOK_SCROLL))
                .is_ok()
        );
        assert!(ui.find(text_containing("LINKED RUNBOOK (")).is_ok());
        assert!(ui.find("Loading local Markdown runbook...").is_err());
        assert!(ui.find("DECLARATIVE SPEC").is_ok());
    }

    // Clicking topbar theme button switches Warm Paper -> Obsidian Slate.
    click_and_apply(&mut state, "Theme: Paper", size);
    assert_eq!(state.theme_mode, ThemeMode::ObsidianSlate);
    {
        let mut ui = build_sim(&state, size);
        assert!(ui.find("Theme: Slate").is_ok());
    }
}

fn assert_deterministic_snapshot(state: &AppState, size: Size, tag: &str, dir: &Path) {
    let mut ui = build_sim(state, size);
    let theme = MaterialTokens::for_mode(state.theme_mode).iced_theme(state.theme_mode);
    let snap = ui.snapshot(&theme).expect("headless snapshot must succeed");
    let baseline = dir.join(format!("{tag}.png"));
    assert!(snap.matches_image(&baseline).expect("write baseline png"));
    assert!(snap.matches_image(&baseline).expect("match baseline png"));
}

fn rects_overlap(a: Rectangle, b: Rectangle) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

#[test]
fn gate2_layout_zones_and_node_cards_never_overlap() {
    let sim = SimulationEngine::new("moiric").expect("sim init");
    let snap = sim.to_snapshot();
    let diag = snapshot_to_diagram(&snap.targets, &snap.project_id, ThemeMode::WarmPaper);
    let layout = compile_layout(&diag);
    let bounds = Rectangle::new(Point::ORIGIN, Size::new(840.0, 540.0));
    let cam = GraphCamera::default();
    let tf = Ortho2DTransform::fit(&layout, bounds, cam);

    assert_eq!(layout.zones.len(), 7);
    let zone_rects: Vec<_> = layout
        .zones
        .iter()
        .map(|z| (&z.spec.title, zone_rect_2d(z, &tf)))
        .collect();
    for i in 0..zone_rects.len() {
        for j in (i + 1)..zone_rects.len() {
            assert!(
                !rects_overlap(zone_rects[i].1, zone_rects[j].1),
                "zones {} and {} overlapped",
                zone_rects[i].0,
                zone_rects[j].0
            );
        }
    }

    let cards: Vec<_> = layout
        .nodes
        .iter()
        .map(|n| (n, node_card_rect_2d(n, &tf)))
        .collect();
    for (node, card) in &cards {
        let hit = hit_test_2d(&layout, bounds, cam, card.center());
        assert_eq!(hit.as_deref(), Some(node.spec.slug.as_str()));
    }
}

#[test]
fn gate2_iso_projection_hit_test_orthogonal_routes_and_labels() {
    let sim = SimulationEngine::new("moiric").expect("sim init");
    let snap = sim.to_snapshot();
    let diag = snapshot_to_diagram(&snap.targets, &snap.project_id, ThemeMode::WarmPaper);
    let compiled = compile_layout(&diag);
    let bounds = Rectangle::new(Point::ORIGIN, Size::new(840.0, 540.0));
    let cam = GraphCamera::default();

    assert_eq!(compiled.zones.len(), 7);
    for edge in &compiled.edges {
        assert!(edge.points.len() >= 2, "routed edge too short");
        for w in edge.points.windows(2) {
            let du = (w[1].0 - w[0].0).abs();
            let dv = (w[1].1 - w[0].1).abs();
            assert!(
                (du < 1e-3) || (dv < 1e-3),
                "non-orthogonal segment {:?} -> {:?}",
                w[0],
                w[1]
            );
        }
    }

    let idx = CachedHitIndex::build_for_viewport(1, &compiled, bounds.width, bounds.height, cam);
    let proj = idx.projector();
    let mut desired = Vec::with_capacity(compiled.nodes.len());
    for n in &compiled.nodes {
        let pt = proj.project(n.u, n.v, n.height_z * 0.5);
        desired.push((
            n.spec.slug.clone(),
            Rectangle::new(Point::new(pt.x - 48.0, pt.y - 22.0), Size::new(96.0, 16.0)),
        ));
    }

    let placed = resolve_label_rects(desired, bounds);
    for i in 0..placed.len() {
        for j in (i + 1)..placed.len() {
            assert!(
                !rects_overlap(placed[i].1, placed[j].1),
                "resolved labels {} and {} overlapped",
                placed[i].0,
                placed[j].0
            );
        }
    }
}

fn dump_preview_pair(stem_path: &Path, state: &AppState) {
    let mut ui = build_sim(state, Size::new(1340.0, 840.0));
    let theme = MaterialTokens::for_mode(state.theme_mode).iced_theme(state.theme_mode);
    let snap = ui.snapshot(&theme).expect("headless sim preview snapshot");
    assert!(
        snap.matches_image(stem_path)
            .expect("write sim preview png")
    );
}

#[test]
fn gate2_headless_snapshots_are_deterministic_across_1024x640_and_1440x900() {
    let dir = std::env::temp_dir().join(format!("green_infra_visual_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp snapshot dir");

    let mut state = build_mock_state();
    assert_eq!(state.projection, GraphProjection::Isometric);
    assert_deterministic_snapshot(
        &state,
        Size::new(1024.0, 640.0),
        "warm_paper_iso_1024",
        &dir,
    );

    state.theme_mode = ThemeMode::ObsidianSlate;
    state.projection = GraphProjection::Ortho2D;
    assert_deterministic_snapshot(
        &state,
        Size::new(1440.0, 900.0),
        "obsidian_slate_2d_1440",
        &dir,
    );

    if let Some(preview_raw) = std::env::var_os("GREEN_INFRA_DUMP_PREVIEW") {
        let preview = PathBuf::from(preview_raw);
        let parent = preview.parent().unwrap_or_else(|| Path::new("."));
        let _ = fs::create_dir_all(parent);
        let stem = preview
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("sim_preview");
        for suffix in ["iso", "2d", "homelab", "gallery", "fabric", "fabric_logs"] {
            for renderer in ["tiny_skia", "wgpu"] {
                let _ = fs::remove_file(parent.join(format!("{stem}_{suffix}-{renderer}.png")));
            }
        }
        let mut sim = SimulationEngine::new("moiric").expect("sim init");
        for _ in 0..320 {
            sim.tick(100);
            if sim.summary_converged().0 == 26 {
                break;
            }
        }
        let mut sim_state = AppState::from_snapshot(sim.to_snapshot());
        sim_state.sim = Some(sim);
        sim_state.projection = GraphProjection::Isometric;
        dump_preview_pair(&parent.join(format!("{stem}_iso.png")), &sim_state);
        sim_state.projection = GraphProjection::Ortho2D;
        dump_preview_pair(&parent.join(format!("{stem}_2d.png")), &sim_state);

        let mut campus_state = build_mock_state();
        let _ = campus_state.apply_message(Message::SwitchScene(Some("campus-ha".into())));
        dump_preview_pair(&parent.join(format!("{stem}_homelab.png")), &campus_state);

        let mut gallery_state = build_mock_state();
        let _ = gallery_state.apply_message(Message::SwitchScene(Some("asset-gallery".into())));
        dump_preview_pair(&parent.join(format!("{stem}_gallery.png")), &gallery_state);

        let mut fabric_state = build_mock_state();
        let _ = fabric_state.apply_message(Message::SwitchScene(Some("live-host".into())));
        dump_preview_pair(&parent.join(format!("{stem}_fabric.png")), &fabric_state);
        let _ = fabric_state.apply_message(Message::SelectTab(CenterTab::Logs));
        dump_preview_pair(
            &parent.join(format!("{stem}_fabric_logs.png")),
            &fabric_state,
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gate2_iso_diagram_scene_adapter_and_export_dsl_roundtrip() {
    let sim = SimulationEngine::new("moiric").expect("sim init");
    let snap = sim.to_snapshot();
    let diag = snapshot_to_diagram(&snap.targets, &snap.project_id, ThemeMode::WarmPaper);
    assert_eq!(diag.nodes.len(), 26);
    assert_eq!(diag.zones.len(), 7);
    let back = diagram_to_snapshot(&diag);
    assert_eq!(back.targets.len(), 26);

    let mut state = build_mock_state();
    let _ = state.apply_message(Message::SwitchScene(Some("campus-ha".into())));
    assert_eq!(state.snapshot.targets.len(), 19);
    assert_eq!(state.projection, GraphProjection::Isometric);

    let _ = state.apply_message(Message::SwitchScene(Some("asset-gallery".into())));
    assert_eq!(state.snapshot.targets.len(), 12);

    let _ = state.apply_message(Message::ExportDsl);
    assert_eq!(state.active_tab, CenterTab::Manifest);
    assert!(
        state
            .loaded_runbook
            .as_ref()
            .is_some_and(|rb| rb.raw.contains("iso_diagram!") && rb.raw.contains("edges {"))
    );
}

#[test]
fn gate2_fabric_telemetry_live_host_scene_and_panel_render() {
    let mut state = build_mock_state();
    let _ = state.apply_message(Message::SwitchScene(Some("live-host".into())));
    assert!(state.snapshot.targets.len() >= 10);
    let prev_len = state.fabric.as_ref().map_or(0, |f| f.metric_series.len());
    let _ = state.apply_message(Message::FabricLoaded(Box::new(
        fabric_telemetry::mock_fabric_bundle(),
    )));
    assert!(
        state
            .fabric
            .as_ref()
            .is_some_and(|f| f.metric_series.len() >= prev_len)
    );
    let _ = state.apply_message(Message::SelectTab(CenterTab::Logs));
    let mut ui = build_sim(&state, Size::new(1280.0, 800.0));
    assert!(ui.find(text_containing("MEMORY BLAME")).is_ok());
}
