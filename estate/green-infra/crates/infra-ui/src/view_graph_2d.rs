//! 2D Orthogonal topology projection driven directly by Jacquard's `iso-diagram::CompiledLayout`.

use crate::graph_shapes::{eval_polyline, signal_progress};
use crate::model::AppState;
use crate::sim_types::PulseKind;
use crate::snapshot::{TargetSnapshot, TargetStatus};
use crate::tokens::{MaterialTokens, with_alpha};
use crate::view_graph_conduits::draw_2d_conduit;
use crate::view_graph_hit::GraphCamera;
use crate::view_graph_overlays::{
    CardOverlayCtx, build_focus_set, card_status_color, draw_card_contents, draw_legend, draw_zones,
};
use iced::widget::canvas::{Frame, Path, Stroke};
use iced::{Point, Rectangle, Size, border};
use iso_diagram::layout::{CompiledLayout, GridBounds, PlacedNode, PlacedZone};
use iso_diagram::model::NodeId;
use std::collections::{HashMap, HashSet};

pub const ZONE_HEADER_PX: f32 = 20.0;

/// Linear `(u, v)` -> 2D screen coordinate transform fitted to `CompiledLayout::grid_extent`.
#[derive(Debug, Clone, Copy)]
pub struct Ortho2DTransform {
    pub origin_x: f32,
    pub origin_y: f32,
    pub scale: f32,
    pub u_min: f32,
    pub v_min: f32,
}

impl Ortho2DTransform {
    pub fn fit(layout: &CompiledLayout, bounds: Rectangle, cam: GraphCamera) -> Self {
        let ext = layout.grid_extent;
        let span_u = ext.width().max(1.0);
        let span_v = ext.height().max(1.0);
        let pad_x = 24.0;
        let pad_top = 18.0;
        let pad_bottom = 32.0;
        let avail_w = (bounds.width - pad_x * 2.0).max(160.0);
        let avail_h = (bounds.height - pad_top - pad_bottom).max(120.0);
        let base_scale = (avail_w / span_u).min(avail_h / span_v);
        let scale = base_scale * cam.zoom;
        let draw_w = span_u * scale;
        let draw_h = span_v * scale;
        let origin_x = pad_x + (avail_w - draw_w) * 0.5 + cam.pan_x;
        let origin_y = pad_top + (avail_h - draw_h) * 0.5 + cam.pan_y;
        Self {
            origin_x,
            origin_y,
            scale,
            u_min: ext.u_min,
            v_min: ext.v_min,
        }
    }

    pub fn project_uv(&self, u: f32, v: f32) -> Point {
        Point::new(
            self.origin_x + (u - self.u_min) * self.scale,
            self.origin_y + (v - self.v_min) * self.scale,
        )
    }

    pub fn rect_for_bounds(&self, gb: GridBounds) -> Rectangle {
        let p0 = self.project_uv(gb.u_min, gb.v_min);
        let p1 = self.project_uv(gb.u_max, gb.v_max);
        Rectangle::new(
            p0,
            Size::new((p1.x - p0.x).max(4.0), (p1.y - p0.y).max(4.0)),
        )
    }
}

pub fn zone_rect_2d(zone: &PlacedZone, tf: &Ortho2DTransform) -> Rectangle {
    tf.rect_for_bounds(zone.bounds)
}

pub fn node_center_2d(node: &PlacedNode, tf: &Ortho2DTransform) -> Point {
    tf.project_uv(node.u, node.v)
}

pub fn node_card_rect_2d(node: &PlacedNode, tf: &Ortho2DTransform) -> Rectangle {
    let center = node_center_2d(node, tf);
    let w = (node.half_u * 2.0 * tf.scale).clamp(26.0, 210.0);
    let h = (node.half_v * 1.45 * tf.scale).clamp(16.0, 38.0);
    Rectangle::new(
        Point::new(center.x - w * 0.5, center.y - h * 0.5),
        Size::new(w, h),
    )
}

pub fn hit_test_2d(
    layout: &CompiledLayout,
    bounds: Rectangle,
    cam: GraphCamera,
    pos: Point,
) -> Option<String> {
    let tf = Ortho2DTransform::fit(layout, bounds, cam);
    layout
        .nodes
        .iter()
        .find(|n| {
            let r = node_card_rect_2d(n, &tf);
            pos.x >= r.x - 3.0
                && pos.x <= r.x + r.width + 3.0
                && pos.y >= r.y - 3.0
                && pos.y <= r.y + r.height + 3.0
        })
        .map(|n| n.spec.slug.clone())
}

pub(crate) fn draw_2d_static(
    frame: &mut Frame,
    layout: &CompiledLayout,
    state: &AppState,
    hovered_urn: Option<&str>,
    cam: GraphCamera,
    bounds: Rectangle,
    t: &MaterialTokens,
) {
    let tf = Ortho2DTransform::fit(layout, bounds, cam);
    let target_map: HashMap<&str, &TargetSnapshot> = state
        .snapshot
        .targets
        .iter()
        .map(|tg| (tg.urn.as_str(), tg))
        .collect();
    let card_rects = build_card_map(layout, &tf);
    let slug_by_id: HashMap<NodeId, &str> = layout
        .nodes
        .iter()
        .map(|n| (n.id, n.spec.slug.as_str()))
        .collect();

    let focus_urn = hovered_urn.unwrap_or(state.selected_urn.as_str());
    let focus_set = build_focus_set(focus_urn, target_map.get(focus_urn).copied());

    draw_zones(frame, layout, &tf, cam.zoom, t);
    draw_2d_edges(
        frame,
        layout,
        &tf,
        &slug_by_id,
        focus_urn,
        hovered_urn.is_some(),
        t,
    );
    draw_2d_nodes(
        frame,
        layout,
        &target_map,
        &card_rects,
        state,
        hovered_urn,
        &focus_set,
        t,
    );
    draw_card_contents(
        frame,
        CardOverlayCtx {
            layout,
            targets: &target_map,
            card_rects: &card_rects,
            state,
            hovered_urn,
            zoom: cam.zoom,
            focus_set: &focus_set,
            tokens: t,
        },
    );
    draw_legend(
        frame,
        bounds.size(),
        cam.zoom,
        "2D Orthogonal",
        "v: 2.5D Iso",
        hovered_urn,
        t,
    );
}

pub(crate) fn draw_2d_overlay(
    frame: &mut Frame,
    layout: &CompiledLayout,
    state: &AppState,
    hovered_urn: Option<&str>,
    cam: GraphCamera,
    bounds: Rectangle,
    t: &MaterialTokens,
) {
    let tf = Ortho2DTransform::fit(layout, bounds, cam);
    let target_map: HashMap<&str, &TargetSnapshot> = state
        .snapshot
        .targets
        .iter()
        .map(|tg| (tg.urn.as_str(), tg))
        .collect();
    let card_rects = build_card_map(layout, &tf);
    let slug_by_id: HashMap<NodeId, &str> = layout
        .nodes
        .iter()
        .map(|n| (n.id, n.spec.slug.as_str()))
        .collect();
    let focus_urn = hovered_urn.unwrap_or(state.selected_urn.as_str());

    for n in &layout.nodes {
        let Some(&card) = card_rects.get(n.spec.slug.as_str()) else {
            continue;
        };
        let Some(target) = target_map.get(n.spec.slug.as_str()) else {
            continue;
        };
        if target.status == TargetStatus::InFlight {
            let pad = 2.5 + (state.anim_phase * 4.2).sin().abs() * 2.5;
            frame.stroke(
                &Path::rounded_rectangle(
                    Point::new(card.x - pad, card.y - pad),
                    Size::new(card.width + pad * 2.0, card.height + pad * 2.0),
                    border::radius(5.0),
                ),
                Stroke::default()
                    .with_color(with_alpha(t.status_warn, 0.55))
                    .with_width(1.4),
            );
        }
    }

    draw_2d_signals(
        frame,
        state,
        layout,
        &tf,
        &target_map,
        &slug_by_id,
        focus_urn,
        t,
    );
}

fn build_card_map<'a>(
    layout: &'a CompiledLayout,
    tf: &Ortho2DTransform,
) -> HashMap<&'a str, Rectangle> {
    layout
        .nodes
        .iter()
        .map(|n| (n.spec.slug.as_str(), node_card_rect_2d(n, tf)))
        .collect()
}

fn draw_2d_edges(
    frame: &mut Frame,
    layout: &CompiledLayout,
    tf: &Ortho2DTransform,
    slug_by_id: &HashMap<NodeId, &str>,
    focus_urn: &str,
    hover_active: bool,
    t: &MaterialTokens,
) {
    let quiet_col = with_alpha(t.border_active, if hover_active { 0.06 } else { 0.14 });
    let mut foreground = Vec::new();
    for edge in &layout.edges {
        let Some(&from_slug) = slug_by_id.get(&edge.from) else {
            continue;
        };
        let Some(&to_slug) = slug_by_id.get(&edge.to) else {
            continue;
        };
        let pts: Vec<Point> = edge
            .points
            .iter()
            .map(|&(u, v)| tf.project_uv(u, v))
            .collect();
        if pts.len() < 2 {
            continue;
        }
        if from_slug == focus_urn || to_slug == focus_urn {
            foreground.push((to_slug == focus_urn, pts));
        } else {
            draw_2d_conduit(frame, &pts, quiet_col, false, t);
        }
    }
    for (is_incoming, pts) in foreground {
        let col = if is_incoming {
            with_alpha(t.instrument_cool, 0.94)
        } else {
            with_alpha(t.accent, 0.94)
        };
        draw_2d_conduit(frame, &pts, col, true, t);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_2d_signals(
    frame: &mut Frame,
    state: &AppState,
    layout: &CompiledLayout,
    tf: &Ortho2DTransform,
    targets: &HashMap<&str, &TargetSnapshot>,
    slug_by_id: &HashMap<NodeId, &str>,
    focus_urn: &str,
    t: &MaterialTokens,
) {
    let Some(sim) = &state.sim else { return };
    for p in &sim.pulses {
        let Some(edge) = layout.edges.iter().find(|e| {
            slug_by_id.get(&e.from).copied() == Some(p.from_urn.as_str())
                && slug_by_id.get(&e.to).copied() == Some(p.to_urn.as_str())
        }) else {
            continue;
        };
        let pts: Vec<Point> = edge
            .points
            .iter()
            .map(|&(u, v)| tf.project_uv(u, v))
            .collect();
        let col = match p.kind {
            PulseKind::Converge => t.status_ok,
            PulseKind::Traffic => t.instrument_cool,
            PulseKind::DriftWave => t.status_warn,
            PulseKind::Recover => t.accent,
        };
        if let Some((pt, _)) = eval_polyline(&pts, p.progress) {
            frame.fill(&Path::circle(pt, 3.8), col);
        }
        if let Some((tail, _)) = eval_polyline(&pts, (p.progress - 0.06).max(0.0)) {
            frame.fill(&Path::circle(tail, 2.0), with_alpha(col, 0.45));
        }
    }
    if sim.playing {
        for (edge_idx, edge) in layout.edges.iter().enumerate() {
            let Some(&from_slug) = slug_by_id.get(&edge.from) else {
                continue;
            };
            let Some(&to_slug) = slug_by_id.get(&edge.to) else {
                continue;
            };
            if from_slug != focus_urn && to_slug != focus_urn {
                continue;
            }
            if !targets
                .get(from_slug)
                .is_some_and(|s| s.status == TargetStatus::Converged)
                || !targets
                    .get(to_slug)
                    .is_some_and(|d| d.status == TargetStatus::Converged)
            {
                continue;
            }
            let pts: Vec<Point> = edge
                .points
                .iter()
                .map(|&(u, v)| tf.project_uv(u, v))
                .collect();
            let seed = ((edge_idx as u64) << 16) ^ 1;
            if let Some(pos) = signal_progress(seed, state.anim_phase, 3.6, 1.3)
                && let Some((pt, _)) = eval_polyline(&pts, pos)
            {
                frame.fill(
                    &Path::circle(pt, 2.8),
                    with_alpha(
                        if to_slug == focus_urn {
                            t.instrument_cool
                        } else {
                            t.accent
                        },
                        0.80,
                    ),
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_2d_nodes(
    frame: &mut Frame,
    layout: &CompiledLayout,
    targets: &HashMap<&str, &TargetSnapshot>,
    card_rects: &HashMap<&str, Rectangle>,
    state: &AppState,
    hovered_urn: Option<&str>,
    focus_set: &HashSet<&str>,
    t: &MaterialTokens,
) {
    let hover_active = hovered_urn.is_some();
    for n in &layout.nodes {
        let urn = n.spec.slug.as_str();
        let Some(&card) = card_rects.get(urn) else {
            continue;
        };
        let Some(target) = targets.get(urn) else {
            continue;
        };
        let selected = urn == state.selected_urn;
        let hovered = hovered_urn == Some(urn);
        let dimmed = hover_active && !focus_set.contains(urn);
        let box_path = Path::rounded_rectangle(card.position(), card.size(), border::radius(4.0));
        frame.fill(
            &box_path,
            if selected || hovered {
                t.surface_selected
            } else {
                t.canvas
            },
        );
        let (bc, bw) = if selected {
            (t.accent, 2.0)
        } else if hovered {
            (t.border_active, 1.5)
        } else if matches!(
            target.status,
            TargetStatus::InFlight | TargetStatus::Drifted | TargetStatus::Poisoned
        ) {
            (card_status_color(target.status, t), 1.2)
        } else {
            (
                if dimmed {
                    with_alpha(t.border_subtle, 0.45)
                } else {
                    t.border_subtle
                },
                1.0,
            )
        };
        frame.stroke(&box_path, Stroke::default().with_color(bc).with_width(bw));
    }
}
