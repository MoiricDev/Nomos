//! Batched 3D conduit tracks, beveled junctions, port collars, and coherent sun shadows.

use crate::graph_shapes::{closed_polygon, polyline_path};
use crate::tokens::{FONT_MONO, MaterialTokens, blend, with_alpha};
use crate::view_graph_iso_draw::{shaping_for, to_pt};
use iced::widget::canvas::{Frame, LineCap, LineJoin, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Size, alignment, border};
use iso_diagram::camera::sun_cast_uv;
use iso_diagram::layout::RoutedEdge;
use iso_diagram::model::EdgeStyle;
use iso_diagram::projection::{IsoProjector, Pt2, Rect2, eval_polyline_pt2};

struct ConduitPalette {
    shadow: Color,
    rim: Color,
    body: Color,
    crest: Color,
}

fn conduit_palette(col: Color, alpha: f32, focused: bool, t: &MaterialTokens) -> ConduitPalette {
    ConduitPalette {
        shadow: with_alpha(t.scrim, if focused { 0.14 } else { 0.06 }),
        rim: with_alpha(blend(col, t.ink_primary, 0.44), alpha),
        body: with_alpha(col, alpha),
        crest: with_alpha(
            blend(col, t.canvas, 0.64),
            if focused { 0.85 } else { 0.48 },
        ),
    }
}

pub(crate) fn round_stroke(col: Color, w: f32) -> Stroke<'static> {
    Stroke::default()
        .with_color(col)
        .with_width(w)
        .with_line_cap(LineCap::Round)
        .with_line_join(LineJoin::Round)
}

fn project_layer(pts: &[(f32, f32)], du: f32, dv: f32, z: f32, proj: &IsoProjector) -> Vec<Point> {
    pts.iter()
        .map(|&(u, v)| to_pt(proj.project(u + du, v + dv, z)))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_iso_conduit(
    frame: &mut Frame,
    edge: &RoutedEdge,
    proj: &IsoProjector,
    col: Color,
    focused: bool,
    hover_active: bool,
    lod_fast: bool,
    t: &MaterialTokens,
) {
    if edge.points.len() < 2 {
        return;
    }
    let alpha = if focused {
        1.0
    } else if hover_active {
        0.16
    } else {
        0.56
    };
    let pal = conduit_palette(col, alpha, focused, t);
    let s = (proj.tile_w / 28.0).clamp(0.75, 1.35);
    let base = if focused { 5.4 * s } else { 3.1 * s };

    let body_pts = project_layer(&edge.points, 0.0, 0.0, 0.060, proj);
    if lod_fast && !focused {
        let path = match edge.spec.style {
            EdgeStyle::Solid => polyline_path(&body_pts),
            EdgeStyle::Dashed => batched_dashes(&body_pts, 11.5 * s, 6.5 * s),
            EdgeStyle::Dotted => {
                let step = (8.5 * s).max(4.5);
                batched_dashes(&body_pts, 0.5, step - 0.5)
            }
        };
        frame.stroke(&path, round_stroke(pal.body, base));
        return;
    }

    let (su, sv) = sun_cast_uv();
    let shadow_pts = project_layer(&edge.points, 0.060 * su, 0.060 * sv, 0.0, proj);
    let rim_pts = project_layer(&edge.points, 0.0, 0.0, 0.024, proj);
    let crest_pts = project_layer(&edge.points, 0.0, 0.0, 0.082, proj);

    match edge.spec.style {
        EdgeStyle::Solid => {
            frame.stroke(
                &polyline_path(&shadow_pts),
                round_stroke(pal.shadow, base + 1.8),
            );
            frame.stroke(&polyline_path(&rim_pts), round_stroke(pal.rim, base + 1.4));
            frame.stroke(&polyline_path(&body_pts), round_stroke(pal.body, base));
            frame.stroke(
                &polyline_path(&crest_pts),
                round_stroke(pal.crest, (base * 0.28).max(0.85)),
            );
        }
        EdgeStyle::Dashed => {
            let (dash, gap) = (11.5 * s, 6.5 * s);
            frame.stroke(
                &batched_dashes(&shadow_pts, dash, gap),
                round_stroke(pal.shadow, base + 1.8),
            );
            frame.stroke(
                &batched_dashes(&rim_pts, dash, gap),
                round_stroke(pal.rim, base + 1.4),
            );
            frame.stroke(
                &batched_dashes(&body_pts, dash, gap),
                round_stroke(pal.body, base),
            );
            frame.stroke(
                &batched_dashes(&crest_pts, dash, gap),
                round_stroke(pal.crest, (base * 0.28).max(0.85)),
            );
        }
        EdgeStyle::Dotted => {
            let step = (8.5 * s).max(4.5);
            let r = if focused { 2.6 * s } else { 1.6 * s };
            frame.stroke(
                &batched_dashes(&shadow_pts, 0.5, step - 0.5),
                round_stroke(pal.shadow, (r + 0.8) * 2.0),
            );
            frame.stroke(
                &batched_dashes(&rim_pts, 0.5, step - 0.5),
                round_stroke(pal.rim, (r + 0.65) * 2.0),
            );
            frame.stroke(
                &batched_dashes(&body_pts, 0.5, step - 0.5),
                round_stroke(pal.body, r * 2.0),
            );
            frame.stroke(
                &batched_dashes(&crest_pts, 0.4, step - 0.4),
                round_stroke(pal.crest, (r * 0.76).max(1.5)),
            );
        }
    }

    for i in 1..body_pts.len().saturating_sub(1) {
        frame.fill(&Path::circle(shadow_pts[i], base * 0.70), pal.shadow);
        frame.fill(&Path::circle(rim_pts[i], base * 0.72), pal.rim);
        frame.fill(&Path::circle(body_pts[i], base * 0.56), pal.body);
        frame.fill(
            &Path::circle(crest_pts[i], (base * 0.22).max(1.0)),
            pal.crest,
        );
    }

    if focused {
        for i in [0, body_pts.len() - 1] {
            frame.fill(&Path::circle(rim_pts[i], base * 0.78), pal.rim);
            frame.fill(&Path::circle(body_pts[i], base * 0.56), pal.body);
            frame.fill(
                &Path::circle(crest_pts[i], (base * 0.25).max(1.1)),
                pal.crest,
            );
        }
    }
}

/// Builds a single compound `Path` containing all dash segments along `pts` (one draw call).
pub(crate) fn batched_dashes(pts: &[Point], dash: f32, gap: f32) -> Path {
    let step = (dash + gap).max(1.0);
    Path::new(|b| {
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
    })
}

pub(crate) fn swept_chevron_pts(c: Pt2, dir: Pt2, len: f32, half_w: f32, notch: f32) -> [Point; 4] {
    let perp = Pt2::new(-dir.y, dir.x);
    let tip = c + dir.scale(len * 0.52);
    let back = c - dir.scale(len * 0.48);
    let lw = back + perp.scale(half_w);
    let rw = back - perp.scale(half_w);
    let inner = back + dir.scale(notch);
    [to_pt(tip), to_pt(lw), to_pt(inner), to_pt(rw)]
}

fn shift_pts(pts: &[Point; 4], dx: f32, dy: f32) -> [Point; 4] {
    pts.map(|p| Point::new(p.x + dx, p.y + dy))
}

pub(crate) fn draw_iso_chevron(
    frame: &mut Frame,
    edge: &RoutedEdge,
    proj: &IsoProjector,
    col: Color,
    focused: bool,
    hover_active: bool,
    t: &MaterialTokens,
) -> iso_diagram::projection::Rect2 {
    let alpha = if focused {
        1.0
    } else if hover_active {
        0.18
    } else {
        0.72
    };
    let pal = conduit_palette(col, alpha, focused, t);
    let s = (proj.tile_w / 28.0).clamp(0.75, 1.35);
    let (mid, dir) = eval_polyline_pt2(&edge.points, edge.chevron_t, proj);
    let (mu, mv) = proj.unproject_floor(mid.x, mid.y);
    let (su, sv) = sun_cast_uv();
    let lifted = proj.project(mu, mv, 0.060);
    let shad_c = proj.project(mu + 0.075 * su, mv + 0.075 * sv, 0.0);

    let (len, hw, notch) = if focused {
        (14.0 * s, 7.6 * s, 3.2 * s)
    } else {
        (9.2 * s, 5.2 * s, 2.1 * s)
    };
    let top_pts = swept_chevron_pts(lifted, dir, len, hw, notch);
    let shad_pts = shift_pts(&top_pts, shad_c.x - lifted.x, shad_c.y - lifted.y);
    let wall_pts = shift_pts(&top_pts, 0.0, 1.9 * s);

    frame.fill(&closed_polygon(&shad_pts), pal.shadow);
    let wall_poly = closed_polygon(&wall_pts);
    frame.stroke(
        &wall_poly,
        round_stroke(with_alpha(t.canvas, 0.92), 2.2 * s),
    );
    frame.fill(&wall_poly, pal.rim);

    let top_poly = closed_polygon(&top_pts);
    frame.fill(&top_poly, pal.body);
    frame.stroke(&top_poly, round_stroke(pal.rim, 1.15));
    frame.stroke(
        &Path::line(top_pts[2], top_pts[0]),
        round_stroke(pal.crest, 1.2 * s),
    );

    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for p in top_pts {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    iso_diagram::projection::Rect2::new(
        min_x,
        min_y,
        (max_x - min_x).max(4.0),
        (max_y - min_y).max(4.0),
    )
}

pub(crate) fn draw_iso_pulse(
    frame: &mut Frame,
    pos_uv: (f32, f32),
    proj: &IsoProjector,
    col: Color,
    t: &MaterialTokens,
) {
    let s = (proj.tile_w / 28.0).clamp(0.75, 1.35);
    let (su, sv) = sun_cast_uv();
    let lifted = proj.project(pos_uv.0, pos_uv.1, 0.072);
    let shad = proj.project(pos_uv.0 + 0.08 * su, pos_uv.1 + 0.08 * sv, 0.0);
    let rim = blend(col, t.ink_primary, 0.40);
    let crest = blend(col, t.canvas, 0.75);
    frame.fill(
        &Path::circle(to_pt(shad), 4.2 * s),
        with_alpha(t.scrim, 0.16),
    );
    frame.fill(&Path::circle(to_pt(lifted), 4.9 * s), rim);
    frame.fill(&Path::circle(to_pt(lifted), 3.9 * s), col);
    frame.fill(
        &Path::circle(Point::new(lifted.x, lifted.y - 0.8 * s), 1.4 * s),
        crest,
    );
}

pub(crate) fn draw_2d_conduit(
    frame: &mut Frame,
    pts: &[Point],
    col: Color,
    focused: bool,
    t: &MaterialTokens,
) {
    if pts.len() < 2 {
        return;
    }
    if !focused {
        frame.stroke(&polyline_path(pts), round_stroke(col, 1.35));
        return;
    }
    let rim = blend(col, t.ink_primary, 0.40);
    let crest = blend(col, t.canvas, 0.55);
    let shad: Vec<Point> = pts
        .iter()
        .map(|p| Point::new(p.x + 0.6, p.y + 1.6))
        .collect();
    frame.stroke(
        &polyline_path(&shad),
        round_stroke(with_alpha(t.scrim, 0.14), 4.4),
    );
    frame.stroke(&polyline_path(pts), round_stroke(rim, 4.4));
    frame.stroke(&polyline_path(pts), round_stroke(col, 2.7));
    frame.stroke(&polyline_path(pts), round_stroke(crest, 0.9));

    for &b in pts.iter().skip(1).take(pts.len().saturating_sub(2)) {
        frame.fill(&Path::circle(b, 3.0), rim);
        frame.fill(&Path::circle(b, 2.0), col);
    }

    let tip = pts[pts.len() - 1];
    let prev = pts[pts.len() - 2];
    let (dx, dy) = (tip.x - prev.x, tip.y - prev.y);
    let dlen = dx.hypot(dy).max(1.0);
    let dir = Pt2::new(dx / dlen, dy / dlen);
    let center = Pt2::new(tip.x - dir.x * 5.8, tip.y - dir.y * 5.8);
    let chev = swept_chevron_pts(center, dir, 11.5, 6.2, 2.6);
    let chev_shad = shift_pts(&chev, 0.6, 1.8);
    frame.fill(&closed_polygon(&chev_shad), with_alpha(t.scrim, 0.16));
    let poly = closed_polygon(&chev);
    frame.stroke(&poly, round_stroke(with_alpha(t.canvas, 0.92), 2.4));
    frame.fill(&poly, col);
    frame.stroke(&poly, round_stroke(rim, 1.1));
}

pub(crate) fn draw_edge_label(
    frame: &mut Frame,
    edge: &RoutedEdge,
    proj: &IsoProjector,
    col: Color,
    t: &MaterialTokens,
) -> Option<Rect2> {
    let label = edge.spec.label.as_ref()?;
    let label_t = if edge.chevron_t > 0.50 {
        (edge.chevron_t - 0.16).clamp(0.18, 0.82)
    } else {
        (edge.chevron_t + 0.16).clamp(0.18, 0.82)
    };
    let (lpt, _) = eval_polyline_pt2(&edge.points, label_t, proj);
    let lifted_y = lpt.y - 0.060 * proj.scale_z;
    let bw = (label.chars().count() as f32) * 5.8 + 10.0;
    let rect = Rectangle::new(
        Point::new(lpt.x - bw * 0.5, lifted_y - 8.0),
        Size::new(bw, 16.0),
    );
    let pill = Path::rounded_rectangle(rect.position(), rect.size(), border::radius(3.5));
    frame.fill(&pill, t.canvas);
    frame.stroke(&pill, Stroke::default().with_color(col).with_width(1.0));
    frame.fill_text(Text {
        content: label.clone(),
        position: Point::new(rect.center_x(), rect.center_y()),
        color: col,
        size: 9.0.into(),
        font: FONT_MONO,
        align_x: iced::widget::text::Alignment::Center,
        align_y: alignment::Vertical::Center,
        shaping: shaping_for(label),
        ..Text::default()
    });
    Some(Rect2::new(rect.x, rect.y, rect.width, rect.height))
}
