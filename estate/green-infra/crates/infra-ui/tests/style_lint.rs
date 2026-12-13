#![forbid(unsafe_code)]

use infra_ui::mock_backend::{MOCK_LONG_DISPLAY, edge_cases_snapshot};
use infra_ui::snapshot::TargetStatus;
use std::collections::BTreeSet;

#[test]
fn gate1_views_and_main_forbid_raw_colors_themes_gradients_glows_and_italics() {
    let forbidden = [
        "Color::from_rgb",
        "Color::from_rgba",
        "Color::from_rgb8",
        "Color::from_rgba8",
        "Theme::Dark",
        "Theme::Light",
        "Gradient",
        "Background::Gradient",
        "blur_radius",
        "Style::Italic",
    ];
    let sources = [
        ("main.rs", include_str!("../src/main.rs")),
        ("cli.rs", include_str!("../src/cli.rs")),
        ("app_tabs.rs", include_str!("../src/app_tabs.rs")),
        ("ui_forwarder.rs", include_str!("../src/ui_forwarder.rs")),
        ("model_scene.rs", include_str!("../src/model_scene.rs")),
        ("model_demo.rs", include_str!("../src/model_demo.rs")),
        ("services.rs", include_str!("../src/services.rs")),
        ("view.rs", include_str!("../src/view.rs")),
        ("view_app_ui.rs", include_str!("../src/view_app_ui.rs")),
        (
            "view_app_ui_ops.rs",
            include_str!("../src/view_app_ui_ops.rs"),
        ),
        ("view_chrome.rs", include_str!("../src/view_chrome.rs")),
        (
            "view_context_menu.rs",
            include_str!("../src/view_context_menu.rs"),
        ),
        (
            "view_dashboard.rs",
            include_str!("../src/view_dashboard.rs"),
        ),
        (
            "view_dashboard_kpi.rs",
            include_str!("../src/view_dashboard_kpi.rs"),
        ),
        ("view_fabric.rs", include_str!("../src/view_fabric.rs")),
        ("view_sidebar.rs", include_str!("../src/view_sidebar.rs")),
        ("view_tabs.rs", include_str!("../src/view_tabs.rs")),
        ("view_graph.rs", include_str!("../src/view_graph.rs")),
        ("view_graph_2d.rs", include_str!("../src/view_graph_2d.rs")),
        (
            "view_graph_anim.rs",
            include_str!("../src/view_graph_anim.rs"),
        ),
        (
            "view_graph_cache.rs",
            include_str!("../src/view_graph_cache.rs"),
        ),
        (
            "view_graph_conduits.rs",
            include_str!("../src/view_graph_conduits.rs"),
        ),
        (
            "view_graph_hit.rs",
            include_str!("../src/view_graph_hit.rs"),
        ),
        (
            "view_graph_iso.rs",
            include_str!("../src/view_graph_iso.rs"),
        ),
        (
            "view_graph_iso_draw.rs",
            include_str!("../src/view_graph_iso_draw.rs"),
        ),
        (
            "view_graph_overlays.rs",
            include_str!("../src/view_graph_overlays.rs"),
        ),
        ("scene_adapter.rs", include_str!("../src/scene_adapter.rs")),
        ("graph_shapes.rs", include_str!("../src/graph_shapes.rs")),
        (
            "view_telemetry.rs",
            include_str!("../src/view_telemetry.rs"),
        ),
        (
            "view_inspector.rs",
            include_str!("../src/view_inspector.rs"),
        ),
        ("view_palette.rs", include_str!("../src/view_palette.rs")),
    ];
    for (file, src) in sources {
        for pat in forbidden {
            assert!(
                !src.contains(pat),
                "Hallmark Gate 1 violation: `{pat}` in {file}"
            );
        }
    }
}

#[test]
fn gate1_mock_edge_cases_covers_60_char_urn_all_statuses_and_honest_metrics() {
    assert_eq!(MOCK_LONG_DISPLAY.chars().count(), 60);
    let snap = edge_cases_snapshot("moiric");
    assert!(
        snap.targets
            .iter()
            .any(|t| t.display_name == MOCK_LONG_DISPLAY)
    );
    assert!(snap.targets.iter().any(|t| t.latency_ms.is_none()));
    assert!(snap.targets.iter().any(|t| t.latency_ms == Some(14)));
    assert!(
        snap.targets
            .iter()
            .any(|t| !t.upstream.is_empty() && !t.downstream.is_empty())
    );

    let statuses: BTreeSet<&'static str> = snap.targets.iter().map(|t| t.status.label()).collect();
    for expected in [
        TargetStatus::Converged.label(),
        TargetStatus::Planned.label(),
        TargetStatus::InFlight.label(),
        TargetStatus::Drifted.label(),
        TargetStatus::Poisoned.label(),
    ] {
        assert!(
            statuses.contains(expected),
            "missing status {expected} in MockBackend"
        );
    }
}
