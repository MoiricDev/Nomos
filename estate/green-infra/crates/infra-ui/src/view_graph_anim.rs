//! Satisfactory-inspired dynamic 3D animations with localized tiny-skia damage bounds.

use crate::graph_shapes::{closed_polygon, signal_progress};
use crate::model::AppState;
use crate::sim_types::PulseKind;
use crate::tokens::{MaterialTokens, blend, with_alpha};
use crate::view_graph_conduits::{draw_iso_pulse, round_stroke};
use crate::view_graph_iso_draw::to_pt;
use iced::widget::canvas::{Frame, Path, Stroke};
use iced::{Color, Point};
use iso_diagram::camera::{eval_polyline_uv, sun_cast_uv};
use iso_diagram::layout::{CompiledLayout, PlacedNode, RoutedEdge};
use iso_diagram::model::{Asset, NodeId, NodeStatus};
use iso_diagram::projection::IsoProjector;
use std::f32::consts::TAU;

pub(crate) fn draw_satisfactory_overlay(
    frame: &mut Frame,
    layout: &CompiledLayout,
    state: &AppState,
    hovered_urn: Option<&str>,
    proj: &IsoProjector,
    t: &MaterialTokens,
) {
    let focus_urn = hovered_urn.unwrap_or(state.selected_urn.as_str());
    let phase = state.anim_phase;
    let low_detail = state.ui_gov.low_detail_mode();

    if state.animations_enabled {
        if !low_detail {
            draw_conveyor_ticks(frame, layout, proj, focus_urn, state.demo_mode, phase, t);
        }
        draw_conveyor_parcels(
            frame,
            layout,
            proj,
            focus_urn,
            state.demo_mode,
            low_detail,
            phase,
            t,
        );
        draw_machine_telemetry(frame, layout, proj, focus_urn, low_detail, phase, t);
    }
    draw_sim_pulses(frame, layout, state, proj, t);
}

fn find_node(nodes: &[PlacedNode], id: NodeId) -> Option<&PlacedNode> {
    nodes.iter().find(|n| n.id == id)
}

/// Emits localized per-tick line primitives so `iced_tiny_skia` restricts damage rects to ~6px boxes.
fn draw_conveyor_ticks(
    frame: &mut Frame,
    layout: &CompiledLayout,
    proj: &IsoProjector,
    focus_urn: &str,
    demo_mode: bool,
    phase: f32,
    t: &MaterialTokens,
) {
    let s = (proj.tile_w / 28.0).clamp(0.75, 1.35);
    let tick_stroke = round_stroke(with_alpha(blend(t.accent, t.canvas, 0.45), 0.72), 1.8 * s);
    let scroll = (phase * 0.62).rem_euclid(1.0);
    for edge in &layout.edges {
        if edge.points.len() < 2
            || !is_belt_active(edge, &layout.nodes, focus_urn, demo_mode)
            || !is_focused_edge(edge, &layout.nodes, focus_urn)
        {
            continue;
        }
        for k in 0..8 {
            let u_t = (scroll + k as f32 * 0.125).rem_euclid(1.0);
            let (pos_uv, dir_uv) = eval_polyline_uv(&edge.points, u_t);
            let p0 = to_pt(proj.project(
                pos_uv.0 - dir_uv.0 * 0.045,
                pos_uv.1 - dir_uv.1 * 0.045,
                0.072,
            ));
            let p1 = to_pt(proj.project(
                pos_uv.0 + dir_uv.0 * 0.045,
                pos_uv.1 + dir_uv.1 * 0.045,
                0.072,
            ));
            frame.stroke(&Path::line(p0, p1), tick_stroke);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_conveyor_parcels(
    frame: &mut Frame,
    layout: &CompiledLayout,
    proj: &IsoProjector,
    focus_urn: &str,
    demo_mode: bool,
    low_detail: bool,
    phase: f32,
    t: &MaterialTokens,
) {
    let mut trunk_budget = if low_detail {
        0usize
    } else if demo_mode {
        10usize
    } else {
        7usize
    };
    for (idx, edge) in layout.edges.iter().enumerate() {
        if edge.points.len() < 2 {
            continue;
        }
        let focused = is_focused_edge(edge, &layout.nodes, focus_urn);
        if !focused {
            if trunk_budget == 0 || !is_belt_active(edge, &layout.nodes, focus_urn, demo_mode) {
                continue;
            }
            trunk_budget -= 1;
        }
        let Some(dst) = find_node(&layout.nodes, edge.to) else {
            continue;
        };
        let jammed = matches!(dst.spec.status, NodeStatus::Degraded | NodeStatus::Failed);
        let speed = if jammed {
            0.07
        } else if focused {
            0.42
        } else {
            0.28
        };
        let offset = (idx as f32) * 0.21;
        let col = if jammed {
            t.status_warn
        } else {
            t.tint_color(edge.spec.tint)
        };
        let count = if focused && !low_detail {
            2usize
        } else {
            1usize
        };
        for slot in 0..count {
            let p_t = (phase * speed + offset + (slot as f32) * 0.5).rem_euclid(1.0);
            let (pu, pv) = eval_polyline_uv(&edge.points, p_t).0;
            draw_mini_crate(frame, proj, pu, pv, col, low_detail, t);
        }
    }
}

fn draw_mini_crate(
    frame: &mut Frame,
    proj: &IsoProjector,
    pu: f32,
    pv: f32,
    col: Color,
    low_detail: bool,
    t: &MaterialTokens,
) {
    if !low_detail {
        let (su, sv) = sun_cast_uv();
        let sc = proj.project(pu + 0.12 * su, pv + 0.12 * sv, 0.0);
        let r = (proj.tile_w * 0.095).clamp(2.4, 5.2);
        frame.fill(&Path::circle(to_pt(sc), r), with_alpha(t.scrim, 0.18));
    }

    let c = proj.box_prism(pu, pv, 0.068, 0.068, 0.068, 0.145);
    let sw = (proj.tile_w * 0.025).clamp(0.7, 1.2);
    let outline = with_alpha(t.ink_primary, 0.72);
    let faces = [
        (
            0.0f32,
            1.0f32,
            [c[3], c[2], c[6], c[7]],
            blend(col, t.rail, 0.35),
        ),
        (
            1.0f32,
            0.0f32,
            [c[2], c[1], c[5], c[6]],
            blend(col, t.ink_primary, 0.32),
        ),
        (
            0.0f32,
            -1.0f32,
            [c[0], c[1], c[5], c[4]],
            blend(col, t.ink_primary, 0.32),
        ),
        (
            -1.0f32,
            0.0f32,
            [c[0], c[3], c[7], c[4]],
            blend(col, t.rail, 0.35),
        ),
    ];
    for (nu, nv, pts, fill_col) in faces {
        if proj.face_visible(nu, nv) {
            let poly = closed_polygon(&pts.map(to_pt));
            frame.fill(&poly, fill_col);
            frame.stroke(&poly, Stroke::default().with_color(outline).with_width(sw));
        }
    }
    let top_poly = closed_polygon(&[to_pt(c[0]), to_pt(c[1]), to_pt(c[2]), to_pt(c[3])]);
    frame.fill(&top_poly, blend(col, t.canvas, 0.32));
    frame.stroke(
        &top_poly,
        Stroke::default().with_color(outline).with_width(sw),
    );
    if !low_detail {
        let stripe = Path::line(
            Point::new((c[0].x + c[3].x) * 0.5, (c[0].y + c[3].y) * 0.5),
            Point::new((c[1].x + c[2].x) * 0.5, (c[1].y + c[2].y) * 0.5),
        );
        frame.stroke(&stripe, round_stroke(t.canvas, (sw * 1.1).max(0.9)));
    }
}

fn draw_machine_telemetry(
    frame: &mut Frame,
    layout: &CompiledLayout,
    proj: &IsoProjector,
    focus_urn: &str,
    low_detail: bool,
    phase: f32,
    t: &MaterialTokens,
) {
    for (idx, node) in layout.nodes.iter().enumerate() {
        let local_p = phase + (idx as f32) * 0.37;
        match node.spec.status {
            NodeStatus::Active => {
                // Satisfactory build-gun vertical scan ring sweeping bottom -> top.
                let sweep_z = 0.04 + (local_p * 1.15).rem_euclid(1.0) * (node.height_z + 0.04);
                let ring = proj.box_prism(
                    node.u,
                    node.v,
                    node.half_u + 0.08,
                    node.half_v + 0.08,
                    sweep_z,
                    sweep_z,
                );
                let pts = [
                    to_pt(ring[4]),
                    to_pt(ring[5]),
                    to_pt(ring[6]),
                    to_pt(ring[7]),
                ];
                frame.stroke(
                    &closed_polygon(&pts),
                    Stroke::default()
                        .with_color(with_alpha(t.instrument_cool, 0.85))
                        .with_width(1.6),
                );
            }
            NodeStatus::Degraded | NodeStatus::Failed => {
                let pulse = 0.45 + 0.55 * (local_p * 5.0).sin().abs();
                let col = if node.spec.status == NodeStatus::Failed {
                    t.status_err
                } else {
                    t.status_warn
                };
                let ring = proj.box_prism(
                    node.u,
                    node.v,
                    node.half_u + 0.14,
                    node.half_v + 0.14,
                    0.02,
                    0.02,
                );
                let pts = [
                    to_pt(ring[4]),
                    to_pt(ring[5]),
                    to_pt(ring[6]),
                    to_pt(ring[7]),
                ];
                frame.stroke(
                    &closed_polygon(&pts),
                    Stroke::default()
                        .with_color(with_alpha(col, pulse))
                        .with_width(1.9),
                );
            }
            _ => {}
        }

        if low_detail {
            continue;
        }

        if let Asset::Drum { .. } = node.spec.asset {
            let sp = proj.local_sprite_projector(node.u, node.v, 1.48);
            let angle = (phase * 1.3 + idx as f32).rem_euclid(TAU);
            let center = to_pt(sp.project(node.u, node.v, 0.97));
            let tip = to_pt(sp.project(
                node.u + 0.28 * angle.cos(),
                node.v + 0.28 * angle.sin(),
                0.97,
            ));
            frame.stroke(&Path::line(center, tip), round_stroke(t.accent, 1.6));
        }

        if matches!(node.spec.asset, Asset::Lock | Asset::Router)
            && (node.spec.slug == focus_urn || idx % 3 == 0)
        {
            let ping_t = (local_p * 0.48).rem_euclid(1.0);
            let expand = 0.06 + ping_t * 0.34;
            let ring = proj.box_prism(
                node.u,
                node.v,
                node.half_u + expand,
                node.half_v + expand,
                0.015,
                0.015,
            );
            let pts = [
                to_pt(ring[4]),
                to_pt(ring[5]),
                to_pt(ring[6]),
                to_pt(ring[7]),
            ];
            frame.stroke(
                &closed_polygon(&pts),
                Stroke::default()
                    .with_color(with_alpha(t.status_ok, (1.0 - ping_t) * 0.48))
                    .with_width(1.2),
            );
        }

        if let Asset::Rack { blades, pedestal } = node.spec.asset
            && node.spec.slug == focus_urn
        {
            let sp = proj.local_sprite_projector(node.u, node.v, 1.48);
            if sp.face_visible(0.0, 1.0) {
                let count = blades.clamp(1, 5);
                let active_blade = ((phase * 3.5) as usize) % (count as usize);
                let base_z = if pedestal { 0.14 } else { 0.0 };
                let z = base_z + (active_blade as f32) * 0.29 + 0.12;
                let led = to_pt(sp.project(node.u + 0.34, node.v + 0.475, z));
                frame.fill(
                    &Path::circle(led, (sp.tile_w * 0.075).clamp(2.0, 3.6)),
                    t.accent,
                );
            }
        }
    }
}

fn draw_sim_pulses(
    frame: &mut Frame,
    layout: &CompiledLayout,
    state: &AppState,
    proj: &IsoProjector,
    t: &MaterialTokens,
) {
    let Some(sim) = &state.sim else { return };
    for p in &sim.pulses {
        let Some(edge) = layout.edges.iter().find(|e| {
            find_node(&layout.nodes, e.from).is_some_and(|n| n.spec.slug == p.from_urn)
                && find_node(&layout.nodes, e.to).is_some_and(|n| n.spec.slug == p.to_urn)
        }) else {
            continue;
        };
        let col = match p.kind {
            PulseKind::Converge => t.status_ok,
            PulseKind::Traffic => t.instrument_cool,
            PulseKind::DriftWave => t.status_warn,
            PulseKind::Recover => t.accent,
        };
        let pos_uv = eval_polyline_uv(&edge.points, p.progress).0;
        draw_iso_pulse(frame, pos_uv, proj, col, t);
    }
    if sim.playing {
        for (idx, edge) in layout.edges.iter().take(6).enumerate() {
            if let Some(pos_t) = signal_progress((idx as u64) + 1, state.anim_phase, 3.6, 1.3) {
                let pos_uv = eval_polyline_uv(&edge.points, pos_t).0;
                draw_iso_pulse(frame, pos_uv, proj, t.accent, t);
            }
        }
    }
}

fn is_focused_edge(edge: &RoutedEdge, nodes: &[PlacedNode], focus_urn: &str) -> bool {
    find_node(nodes, edge.from).is_some_and(|n| n.spec.slug == focus_urn)
        || find_node(nodes, edge.to).is_some_and(|n| n.spec.slug == focus_urn)
}

fn is_belt_active(
    edge: &RoutedEdge,
    nodes: &[PlacedNode],
    focus_urn: &str,
    demo_mode: bool,
) -> bool {
    if is_focused_edge(edge, nodes, focus_urn) {
        return true;
    }
    demo_mode
        || find_node(nodes, edge.from).is_some_and(|n| {
            matches!(
                n.spec.asset,
                Asset::Rack { .. } | Asset::Switch { .. } | Asset::Lock
            )
        })
}
