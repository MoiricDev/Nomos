//! 2.5D Isometric hardware renderer split into world-geometry (Tier A) and focus/callout (Tier B) layers.

use crate::graph_shapes::closed_polygon;
use crate::model::AppState;
use crate::snapshot::TargetSnapshot;
use crate::tokens::{FONT_MONO, MaterialTokens, with_alpha};
use crate::view_graph_conduits::{draw_edge_label, draw_iso_chevron, draw_iso_conduit};
use crate::view_graph_hit::GraphCamera;
use crate::view_graph_iso_draw::{
    CalloutCtx, ShadowMode, draw_callouts, draw_patterned_poly, draw_prim, shaping_for, to_pt,
};
use crate::view_graph_overlays::build_focus_set;
use iced::widget::canvas::{Frame, Path, Stroke, Text};
use iced::{Color, Point, Rectangle};
use iso_diagram::assets::emit_asset;
use iso_diagram::layout::{CompiledLayout, PlacedNode};
use iso_diagram::model::{Tint, ZoneStyle};
use iso_diagram::projection::{IsoProjector, Rect2};
use std::collections::HashMap;

pub(crate) fn projector_with_cam(
    layout: &CompiledLayout,
    bounds: Rectangle,
    cam: GraphCamera,
) -> IsoProjector {
    let ext = layout.grid_extent;
    let pivot_u = (ext.u_min + ext.u_max) * 0.5;
    let pivot_v = (ext.v_min + ext.v_max) * 0.5;
    let mut p = IsoProjector::fit(layout, bounds.width, bounds.height, 26.0)
        .with_orbit(cam.yaw, cam.pitch, pivot_u, pivot_v);
    p.tile_w *= cam.zoom;
    p.tile_h *= cam.zoom;
    p.scale_z *= cam.zoom;
    let cx = bounds.width * 0.5;
    let cy = bounds.height * 0.52;
    p.origin_x = cx + (p.origin_x - cx) * cam.zoom + cam.pan_x;
    p.origin_y = cy + (p.origin_y - cy) * cam.zoom + cam.pan_y;
    p
}

/// Tier A: renders spatially-chunked viewport grid, zones, base conduits, and depth-sorted 3D hardware sprites.
pub(crate) fn draw_isometric_world(
    frame: &mut Frame,
    layout: &CompiledLayout,
    state: &AppState,
    proj: &IsoProjector,
    bounds: Rectangle,
    lod_fast: bool,
    t: &MaterialTokens,
) {
    draw_floor_grid(frame, bounds, proj, t);
    let _ = draw_zones(frame, layout, proj, t);

    for edge in &layout.edges {
        if edge.points.len() < 2 {
            continue;
        }
        let col = t.tint_color(edge.spec.tint);
        draw_iso_conduit(frame, edge, proj, col, false, false, lod_fast, t);
        if !lod_fast {
            let _ = draw_iso_chevron(frame, edge, proj, col, false, false, t);
        }
    }

    draw_nodes_world(frame, layout, state, proj, lod_fast, t);
}

/// Tier B: renders selected/hovered base collars, behind-node occluded focused conduits, smart callouts, and legend.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_isometric_focus(
    frame: &mut Frame,
    layout: &CompiledLayout,
    state: &AppState,
    hovered_urn: Option<&str>,
    proj: &IsoProjector,
    cam: GraphCamera,
    bounds: Rectangle,
    lod_fast: bool,
    t: &MaterialTokens,
) {
    let targets: HashMap<&str, &TargetSnapshot> = state
        .snapshot
        .targets
        .iter()
        .map(|tg| (tg.urn.as_str(), tg))
        .collect();
    let focus_urn = hovered_urn.unwrap_or(state.selected_urn.as_str());
    let mut focus_set = build_focus_set(focus_urn, targets.get(focus_urn).copied());
    if state.active_service != crate::services::DeployedService::All {
        for tg in &state.snapshot.targets {
            if state.active_service.matches_target(tg) {
                focus_set.insert(tg.urn.as_str());
            }
        }
    }

    let mut obstacles = Vec::with_capacity(layout.zones.len() + 12);
    for z in &layout.zones {
        let anchor = proj.project(
            (z.bounds.u_min + z.bounds.u_max) * 0.5,
            z.bounds.v_max + 0.28,
            0.0,
        );
        let w = (z.spec.title.chars().count() as f32) * 6.4 + 14.0;
        let y = anchor.y + 2.0 * cam.zoom.sqrt();
        obstacles.push(Rect2::new(anchor.x - w * 0.5, y - 2.0, w, 15.0));
    }

    let mut focused_edges = Vec::new();
    for edge in &layout.edges {
        if edge.points.len() < 2 {
            continue;
        }
        let from_slug = layout
            .nodes
            .iter()
            .find(|n| n.id == edge.from)
            .map(|n| n.spec.slug.as_str());
        let to_slug = layout
            .nodes
            .iter()
            .find(|n| n.id == edge.to)
            .map(|n| n.spec.slug.as_str());
        if from_slug == Some(focus_urn) || to_slug == Some(focus_urn) {
            focused_edges.push((edge, t.tint_color(edge.spec.tint)));
        }
    }

    for &(edge, col) in &focused_edges {
        draw_iso_conduit(
            frame,
            edge,
            proj,
            col,
            true,
            hovered_urn.is_some(),
            false,
            t,
        );
        obstacles.push(draw_iso_chevron(
            frame,
            edge,
            proj,
            col,
            true,
            hovered_urn.is_some(),
            t,
        ));
    }
    restamp_occluding_nodes(frame, layout, &focused_edges, state, proj, t);
    for &(edge, col) in &focused_edges {
        if let Some(r) = draw_edge_label(frame, edge, proj, col, t) {
            obstacles.push(r);
        }
    }

    for node in &layout.nodes {
        let urn = node.spec.slug.as_str();
        let selected = urn == state.selected_urn;
        let hovered = hovered_urn == Some(urn);
        if selected || hovered {
            let base = proj.box_prism(
                node.u,
                node.v,
                node.half_u + 0.16,
                node.half_v + 0.16,
                0.01,
                0.01,
            );
            let ring = [
                to_pt(base[4]),
                to_pt(base[5]),
                to_pt(base[6]),
                to_pt(base[7]),
            ];
            frame.stroke(
                &closed_polygon(&ring),
                Stroke::default()
                    .with_color(if selected { t.accent } else { t.border_active })
                    .with_width(2.2),
            );
        }
    }

    draw_callouts(
        frame,
        CalloutCtx {
            layout,
            state,
            proj,
            hovered_urn,
            focus_set: &focus_set,
            obstacles: &obstacles,
            bounds,
            zoom: cam.zoom,
            lod_fast,
            tokens: t,
        },
    );

    let yaw_deg = cam.yaw.to_degrees().round() as i32;
    let mode_tag = format!("2.5D Iso ({yaw_deg}°)");
    crate::view_graph_overlays::draw_legend(
        frame,
        bounds.size(),
        cam.zoom,
        &mode_tag,
        "Right-drag pivot · Right-click menu · v: 2D",
        hovered_urn,
        t,
    );
}

/// Emits 4x4 UV tile grid chunks so tiny-skia damage-rect culling only re-strokes overlapping tiles.
fn draw_floor_grid(frame: &mut Frame, bounds: Rectangle, proj: &IsoProjector, t: &MaterialTokens) {
    const CHUNK: i32 = 4;
    let (mut min_u, mut max_u, mut min_v, mut max_v) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for (sx, sy) in [
        (0.0, 0.0),
        (bounds.width, 0.0),
        (bounds.width, bounds.height),
        (0.0, bounds.height),
    ] {
        let (u, v) = proj.unproject_floor(sx, sy);
        min_u = min_u.min(u);
        max_u = max_u.max(u);
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }
    let u0 = (min_u.floor() as i32 - 2).max(proj.pivot_u as i32 - 64);
    let u1 = (max_u.ceil() as i32 + 2).min(proj.pivot_u as i32 + 64);
    let v0 = (min_v.floor() as i32 - 2).max(proj.pivot_v as i32 - 64);
    let v1 = (max_v.ceil() as i32 + 2).min(proj.pivot_v as i32 + 64);
    let stroke = Stroke::default()
        .with_color(with_alpha(t.border_subtle, 0.42))
        .with_width(0.8);

    let mut cu = u0;
    while cu < u1 {
        let cu_end = (cu + CHUNK).min(u1);
        let u_lim = if cu_end == u1 { u1 } else { cu_end - 1 };
        let mut cv = v0;
        while cv < v1 {
            let cv_end = (cv + CHUNK).min(v1);
            let v_lim = if cv_end == v1 { v1 } else { cv_end - 1 };
            let patch = Path::new(|b| {
                for u in cu..=u_lim {
                    b.move_to(to_pt(proj.project(u as f32, cv as f32, 0.0)));
                    b.line_to(to_pt(proj.project(u as f32, cv_end as f32, 0.0)));
                }
                for v in cv..=v_lim {
                    b.move_to(to_pt(proj.project(cu as f32, v as f32, 0.0)));
                    b.line_to(to_pt(proj.project(cu_end as f32, v as f32, 0.0)));
                }
            });
            frame.stroke(&patch, stroke);
            cv = cv_end;
        }
        cu = cu_end;
    }
}

fn draw_zones(
    frame: &mut Frame,
    layout: &CompiledLayout,
    proj: &IsoProjector,
    t: &MaterialTokens,
) -> Vec<Rect2> {
    let zoom_sqrt = (proj.tile_w / 28.0).clamp(0.5, 2.5).sqrt();
    let mut obstacles = Vec::with_capacity(layout.zones.len());
    for z in &layout.zones {
        let b = z.bounds;
        let pts = [
            to_pt(proj.project(b.u_min, b.v_min, 0.0)),
            to_pt(proj.project(b.u_max, b.v_min, 0.0)),
            to_pt(proj.project(b.u_max, b.v_max, 0.0)),
            to_pt(proj.project(b.u_min, b.v_max, 0.0)),
        ];
        let tint = t.tint_color(z.spec.tint);
        let fill_alpha = match z.spec.style {
            ZoneStyle::Solid => 0.12,
            ZoneStyle::Dashed => 0.06,
            ZoneStyle::Wireframe => 0.0,
        };
        if fill_alpha > 0.0 {
            frame.fill(&closed_polygon(&pts), with_alpha(tint, fill_alpha));
        }
        let border_col = with_alpha(tint, 0.65);
        match z.spec.style {
            ZoneStyle::Solid => frame.stroke(
                &closed_polygon(&pts),
                Stroke::default().with_color(border_col).with_width(1.5),
            ),
            ZoneStyle::Dashed | ZoneStyle::Wireframe => {
                let closed = [pts[0], pts[1], pts[2], pts[3], pts[0]];
                draw_patterned_poly(frame, &closed, border_col, 1.4, 6.0, 4.5);
            }
        }
        let anchor = proj.project((b.u_min + b.u_max) * 0.5, b.v_max + 0.28, 0.0);
        let w = (z.spec.title.chars().count() as f32) * 6.4 + 14.0;
        let y = anchor.y + 2.0 * zoom_sqrt;
        obstacles.push(Rect2::new(anchor.x - w * 0.5, y - 2.0, w, 15.0));
        frame.fill_text(Text {
            content: z.spec.title.clone(),
            position: Point::new(anchor.x, y),
            color: with_alpha(tint, 0.85),
            size: 9.5.into(),
            font: FONT_MONO,
            align_x: iced::widget::text::Alignment::Center,
            shaping: shaping_for(&z.spec.title),
            ..Text::default()
        });
    }
    obstacles
}

/// Re-stamps endpoint & overlapping nodes over focused conduits so arrows exit behind 3D sprites.
fn restamp_occluding_nodes(
    frame: &mut Frame,
    layout: &CompiledLayout,
    focused: &[(&iso_diagram::layout::RoutedEdge, Color)],
    state: &AppState,
    proj: &IsoProjector,
    t: &MaterialTokens,
) {
    if focused.is_empty() {
        return;
    }
    let mut nodes: Vec<&PlacedNode> = layout
        .nodes
        .iter()
        .filter(|n| {
            focused.iter().any(|&(e, _)| {
                n.id == e.from
                    || n.id == e.to
                    || e.points.windows(2).any(|w| {
                        let (u0, u1) = (w[0].0.min(w[1].0), w[0].0.max(w[1].0));
                        let (v0, v1) = (w[0].1.min(w[1].1), w[0].1.max(w[1].1));
                        n.u + n.half_u + 0.35 >= u0
                            && n.u - n.half_u - 0.35 <= u1
                            && n.v + n.half_v + 0.35 >= v0
                            && n.v - n.half_v - 0.35 <= v1
                    })
            })
        })
        .collect();
    nodes.sort_by(|a, b| proj.depth(a.u, a.v).total_cmp(&proj.depth(b.u, b.v)));
    for node in nodes {
        draw_node_sprite(
            frame,
            layout,
            node,
            node.spec.slug == state.selected_urn,
            proj,
            ShadowMode::None,
            t,
        );
    }
}

fn draw_nodes_world(
    frame: &mut Frame,
    layout: &CompiledLayout,
    state: &AppState,
    proj: &IsoProjector,
    lod_fast: bool,
    t: &MaterialTokens,
) {
    let mut ordered: Vec<&PlacedNode> = layout.nodes.iter().collect();
    ordered.sort_by(|a, b| proj.depth(a.u, a.v).total_cmp(&proj.depth(b.u, b.v)));
    let shadows = if lod_fast {
        ShadowMode::Fast
    } else {
        ShadowMode::Full
    };
    for node in ordered {
        draw_node_sprite(
            frame,
            layout,
            node,
            node.spec.slug == state.selected_urn,
            proj,
            shadows,
            t,
        );
    }
}

fn draw_node_sprite(
    frame: &mut Frame,
    layout: &CompiledLayout,
    node: &PlacedNode,
    selected: bool,
    proj: &IsoProjector,
    shadows: ShadowMode,
    t: &MaterialTokens,
) {
    let ztint = node.spec.zone.and_then(|z| {
        layout
            .zones
            .iter()
            .find(|pz| pz.id == z)
            .map(|pz| pz.spec.tint)
    });
    let tint = t.tint_color(node.spec.tint.or(ztint).unwrap_or(Tint::Cobalt));
    let status_col = match node.spec.status {
        iso_diagram::model::NodeStatus::Healthy => t.status_ok,
        iso_diagram::model::NodeStatus::Active => t.instrument_cool,
        iso_diagram::model::NodeStatus::Degraded | iso_diagram::model::NodeStatus::Pending => {
            t.status_warn
        }
        iso_diagram::model::NodeStatus::Failed => t.status_err,
    };
    for prim in emit_asset(node.spec.asset, node.u, node.v, proj) {
        draw_prim(frame, prim, shadows, |tone| {
            t.resolve_tone(tone, tint, status_col, selected)
        });
    }
}
