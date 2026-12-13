//! Low-level isometric canvas primitive, dashed-stroke, and icon-first callout helpers.

use crate::model::AppState;
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, with_alpha};
use crate::view_graph_overlays::ellipsize;
use iced::widget::canvas::{Frame, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Size, alignment, border};
use iso_diagram::assets::{DrawPrim, Tone};
use iso_diagram::layout::{CompiledLayout, PlacedNode};
use iso_diagram::model::Asset;
use iso_diagram::projection::{IsoProjector, Pt2, Rect2, resolve_label_rects_with_obstacles};
use std::collections::HashSet;

pub(crate) struct CalloutCtx<'a> {
    pub layout: &'a CompiledLayout,
    pub state: &'a AppState,
    pub proj: &'a IsoProjector,
    pub hovered_urn: Option<&'a str>,
    pub focus_set: &'a HashSet<&'a str>,
    pub obstacles: &'a [Rect2],
    pub bounds: Rectangle,
    pub zoom: f32,
    pub lod_fast: bool,
    pub tokens: &'a MaterialTokens,
}

/// Renders icon-first node labels: full two-line stem card for focused node only;
/// subtle frameless base micro-tags for unselected visible nodes (skipped in `lod_fast`).
pub(crate) fn draw_callouts(frame: &mut Frame, ctx: CalloutCtx<'_>) {
    let t = ctx.tokens;
    if ctx.lod_fast {
        let target_urn = ctx.hovered_urn.unwrap_or(ctx.state.selected_urn.as_str());
        if let Some(node) = ctx.layout.nodes.iter().find(|n| n.spec.slug == target_urn) {
            let (rect, pt) = focused_desired_card(node, ctx.proj);
            draw_focused_card(frame, node, rect, pt, t);
        }
        return;
    }

    let show_all = ctx.layout.nodes.len() <= 16 || ctx.zoom >= 1.15;
    let is_hero = |a: Asset| {
        matches!(
            a,
            Asset::Rack { .. } | Asset::Firewall | Asset::Switch { .. } | Asset::Drum { .. }
        )
    };
    let mut visible: Vec<&PlacedNode> = ctx
        .layout
        .nodes
        .iter()
        .filter(|n| {
            show_all
                || ctx.focus_set.contains(n.spec.slug.as_str())
                || (ctx.hovered_urn.is_none() && is_hero(n.spec.asset))
        })
        .collect();
    visible.sort_by_key(|n| {
        if n.spec.slug == ctx.state.selected_urn || ctx.hovered_urn == Some(n.spec.slug.as_str()) {
            0
        } else {
            1
        }
    });

    // Include hardware sprite silhouettes as soft obstacles so tags tuck cleanly beneath bases.
    let mut all_obstacles = ctx.obstacles.to_vec();
    for n in &ctx.layout.nodes {
        let top = ctx.proj.project(n.u, n.v, n.height_z);
        let bot = ctx.proj.project(n.u + n.half_u, n.v + n.half_v, 0.0);
        let sw = (n.half_u + n.half_v) * ctx.proj.tile_w * 0.78;
        all_obstacles.push(Rect2::new(
            top.x - sw * 0.5,
            top.y,
            sw,
            (bot.y - top.y).max(16.0),
        ));
    }

    let desired: Vec<(Rect2, Pt2, bool)> = visible
        .iter()
        .map(|n| {
            let is_focused = n.spec.slug == ctx.state.selected_urn
                || ctx.hovered_urn == Some(n.spec.slug.as_str());
            if is_focused {
                let (rect, top) = focused_desired_card(n, ctx.proj);
                (rect, top, true)
            } else {
                let base = ctx
                    .proj
                    .project(n.u + n.half_u * 0.12, n.v + n.half_v * 0.92, 0.0);
                let tw = (n.spec.title.chars().take(18).count() as f32) * 5.6;
                let cw = tw.max(44.0) + 10.0;
                (
                    Rect2::new(base.x - cw * 0.5, base.y + 4.0, cw, 14.0),
                    base,
                    false,
                )
            }
        })
        .collect();

    let desired_pairs: Vec<(Rect2, Pt2)> = desired.iter().map(|&(r, p, _)| (r, p)).collect();
    let placed = resolve_label_rects_with_obstacles(
        &all_obstacles,
        &desired_pairs,
        Rect2::new(8.0, 8.0, ctx.bounds.width - 16.0, ctx.bounds.height - 16.0),
    );

    // Draw unselected micro-tags first so focused card renders crisply on top.
    for ((node, card), &(_, pt, is_focused)) in
        visible.iter().zip(placed.iter()).zip(desired.iter()).rev()
    {
        if is_focused {
            draw_focused_card(frame, node, *card, pt, t);
        } else {
            let tag_pill = Path::rounded_rectangle(
                Point::new(card.x, card.y),
                Size::new(card.w, card.h),
                border::radius(3.0),
            );
            frame.fill(&tag_pill, with_alpha(t.canvas, 0.84));
            frame.fill_text(Text {
                content: ellipsize(&node.spec.title, 18),
                position: Point::new(card.center().x, card.center().y),
                color: t.ink_secondary,
                size: 9.2.into(),
                font: FONT_UI,
                align_x: iced::widget::text::Alignment::Center,
                align_y: alignment::Vertical::Center,
                shaping: shaping_for(&node.spec.title),
                ..Text::default()
            });
        }
    }
}

fn focused_desired_card(node: &PlacedNode, proj: &IsoProjector) -> (Rect2, Pt2) {
    let top = proj.project(node.u, node.v, node.height_z + 0.08);
    let tw = (node.spec.title.chars().take(20).count() as f32) * 6.8;
    let sw = node
        .spec
        .subtitle
        .as_ref()
        .map_or(0.0, |s| (s.chars().take(22).count() as f32) * 5.8);
    let cw = tw.max(sw).max(58.0) + 16.0;
    let ch = if node.spec.subtitle.is_some() {
        29.0
    } else {
        18.0
    };
    (Rect2::new(top.x - cw * 0.5, top.y - ch - 16.0, cw, ch), top)
}

fn draw_focused_card(
    frame: &mut Frame,
    node: &PlacedNode,
    card: Rect2,
    pt: Pt2,
    t: &MaterialTokens,
) {
    let stem = [Point::new(card.center().x, card.bottom()), to_pt(pt)];
    draw_patterned_poly(
        frame,
        &stem,
        with_alpha(t.ink_secondary, 0.78),
        1.2,
        2.0,
        3.0,
    );
    let pill = Path::rounded_rectangle(
        Point::new(card.x, card.y),
        Size::new(card.w, card.h),
        border::radius(4.5),
    );
    frame.fill(&pill, t.surface_selected);
    frame.stroke(
        &pill,
        Stroke::default().with_color(t.accent).with_width(1.6),
    );
    let ty = if node.spec.subtitle.is_some() {
        card.y + 9.0
    } else {
        card.center().y
    };
    frame.fill_text(Text {
        content: ellipsize(&node.spec.title, 20),
        position: Point::new(card.center().x, ty),
        color: t.ink_primary,
        size: 10.0.into(),
        font: FONT_UI,
        align_x: iced::widget::text::Alignment::Center,
        align_y: alignment::Vertical::Center,
        shaping: shaping_for(&node.spec.title),
        ..Text::default()
    });
    if let Some(sub) = &node.spec.subtitle {
        frame.fill_text(Text {
            content: ellipsize(sub, 22),
            position: Point::new(card.center().x, card.y + 21.0),
            color: t.ink_secondary,
            size: 8.8.into(),
            font: FONT_MONO,
            align_x: iced::widget::text::Alignment::Center,
            align_y: alignment::Vertical::Center,
            shaping: shaping_for(sub),
            ..Text::default()
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShadowMode {
    Full,
    Fast,
    None,
}

pub(crate) fn draw_prim<F>(frame: &mut Frame, prim: DrawPrim, shadows: ShadowMode, resolve: F)
where
    F: Fn(Tone) -> Color,
{
    match prim {
        DrawPrim::Polygon {
            pts,
            fill,
            stroke,
            width,
        } => {
            let is_shadow = matches!(
                fill,
                Some(Tone::ShadowSoft | Tone::Shadow | Tone::ShadowCore)
            ) && stroke.is_none();
            if is_shadow
                && (shadows == ShadowMode::None
                    || (shadows == ShadowMode::Fast && fill == Some(Tone::ShadowSoft)))
            {
                return;
            }
            let path = closed_polygon_pt2(&pts);
            if let Some(f) = fill {
                frame.fill(&path, resolve(f));
            }
            if let Some(s) = stroke {
                frame.stroke(
                    &path,
                    Stroke::default().with_color(resolve(s)).with_width(width),
                );
            }
        }
        DrawPrim::Polyline { pts, stroke, width } => {
            frame.stroke(
                &polyline_pt2(&pts),
                Stroke::default()
                    .with_color(resolve(stroke))
                    .with_width(width),
            );
        }
        DrawPrim::Circle {
            center,
            radius,
            fill,
            stroke,
            width,
        } => {
            let path = Path::circle(to_pt(center), radius);
            if let Some(f) = fill {
                frame.fill(&path, resolve(f));
            }
            if let Some(s) = stroke {
                frame.stroke(
                    &path,
                    Stroke::default().with_color(resolve(s)).with_width(width),
                );
            }
        }
    }
}

fn closed_polygon_pt2(pts: &[Pt2]) -> Path {
    Path::new(|b| {
        if let Some((&first, rest)) = pts.split_first() {
            b.move_to(to_pt(first));
            for &p in rest {
                b.line_to(to_pt(p));
            }
            b.close();
        }
    })
}

fn polyline_pt2(pts: &[Pt2]) -> Path {
    Path::new(|b| {
        if let Some((&first, rest)) = pts.split_first() {
            b.move_to(to_pt(first));
            for &p in rest {
                b.line_to(to_pt(p));
            }
        }
    })
}

/// Chooses fast `Shaping::Basic` for pure-ASCII labels and `Advanced` only when needed.
pub(crate) fn shaping_for(s: &str) -> iced::widget::text::Shaping {
    if s.is_ascii() {
        iced::widget::text::Shaping::Basic
    } else {
        iced::widget::text::Shaping::Advanced
    }
}

pub(crate) fn draw_patterned_poly(
    frame: &mut Frame,
    pts: &[Point],
    col: Color,
    w: f32,
    dash: f32,
    gap: f32,
) {
    let step = (dash + gap).max(1.0);
    let batched = Path::new(|b| {
        for pair in pts.windows(2) {
            let (dx, dy) = (pair[1].x - pair[0].x, pair[1].y - pair[0].y);
            let len = dx.hypot(dy);
            if len < 0.5 {
                continue;
            }
            let mut d = 0.0f32;
            while d < len {
                let t0 = d / len;
                let t1 = (d + dash).min(len) / len;
                b.move_to(Point::new(pair[0].x + dx * t0, pair[0].y + dy * t0));
                b.line_to(Point::new(pair[0].x + dx * t1, pair[0].y + dy * t1));
                d += step;
            }
        }
    });
    frame.stroke(&batched, Stroke::default().with_color(col).with_width(w));
}

pub(crate) fn to_pt(p: Pt2) -> Point {
    Point::new(p.x, p.y)
}
