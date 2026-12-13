use crate::graph_shapes::{NodeShape, shape_path};
use crate::model::AppState;
use crate::snapshot::{TargetSnapshot, TargetStatus};
use crate::tokens::{FONT_MONO, MaterialTokens, with_alpha};
use crate::view_graph_2d::{Ortho2DTransform, ZONE_HEADER_PX, zone_rect_2d};
use crate::view_graph_iso_draw::shaping_for;
use iced::widget::canvas::{Frame, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Size, border};
use iso_diagram::layout::CompiledLayout;
use std::collections::{HashMap, HashSet};

pub(crate) fn build_focus_set<'a>(
    focus: &'a str,
    target: Option<&'a TargetSnapshot>,
) -> HashSet<&'a str> {
    let mut set = HashSet::from([focus]);
    if let Some(t) = target {
        for u in &t.upstream {
            set.insert(u.as_str());
        }
        for d in &t.downstream {
            set.insert(d.as_str());
        }
    }
    set
}

pub(crate) fn draw_zones(
    frame: &mut Frame,
    layout: &CompiledLayout,
    tf: &Ortho2DTransform,
    zoom: f32,
    t: &MaterialTokens,
) {
    for z in &layout.zones {
        let rect = zone_rect_2d(z, tf);
        let tint = t.tint_color(z.spec.tint);
        let box_path = Path::rounded_rectangle(rect.position(), rect.size(), border::radius(6.0));
        frame.fill(&box_path, with_alpha(tint, 0.045));
        frame.stroke(
            &box_path,
            Stroke::default()
                .with_color(with_alpha(tint, 0.28))
                .with_width(1.0),
        );

        let sep_y = (rect.y + ZONE_HEADER_PX * zoom.clamp(0.6, 1.4)).min(rect.y + rect.height);
        frame.stroke(
            &Path::line(
                Point::new(rect.x, sep_y),
                Point::new(rect.x + rect.width, sep_y),
            ),
            Stroke::default()
                .with_color(with_alpha(tint, 0.16))
                .with_width(0.8),
        );
        frame.fill_text(Text {
            content: z.spec.title.clone(),
            position: Point::new(rect.x + 8.0, rect.y + 4.0),
            color: with_alpha(tint, 0.90),
            size: 10.0.into(),
            font: FONT_MONO,
            shaping: shaping_for(&z.spec.title),
            ..Text::default()
        });
    }
}

pub(crate) struct CardOverlayCtx<'a> {
    pub layout: &'a CompiledLayout,
    pub targets: &'a HashMap<&'a str, &'a TargetSnapshot>,
    pub card_rects: &'a HashMap<&'a str, Rectangle>,
    pub state: &'a AppState,
    pub hovered_urn: Option<&'a str>,
    pub zoom: f32,
    pub focus_set: &'a HashSet<&'a str>,
    pub tokens: &'a MaterialTokens,
}

pub(crate) fn draw_card_contents(frame: &mut Frame, ctx: CardOverlayCtx<'_>) {
    let t = ctx.tokens;
    let icon_r = (6.2 * ctx.zoom.sqrt()).clamp(4.5, 8.5);
    let hover_active = ctx.hovered_urn.is_some();

    for n in &ctx.layout.nodes {
        let urn = n.spec.slug.as_str();
        let Some(&card) = ctx.card_rects.get(urn) else {
            continue;
        };
        let Some(&target) = ctx.targets.get(urn) else {
            continue;
        };
        let selected = urn == ctx.state.selected_urn;
        let dimmed = hover_active && !ctx.focus_set.contains(urn);

        let shape = NodeShape::from_kind_label(&target.kind_label);
        let stroke_col = card_status_color(target.status, t);
        let icon_center = Point::new(card.x + 14.0, card.center_y());
        let icon = shape_path(shape, icon_center, icon_r);
        frame.fill(
            &icon,
            with_alpha(stroke_col, if dimmed { 0.08 } else { 0.14 }),
        );
        frame.stroke(
            &icon,
            Stroke::default()
                .with_color(if dimmed {
                    with_alpha(stroke_col, 0.35)
                } else {
                    stroke_col
                })
                .with_width(if selected { 1.8 } else { 1.4 }),
        );
        if shape == NodeShape::DoubleRing {
            frame.stroke(
                &Path::circle(icon_center, icon_r * 0.55),
                Stroke::default()
                    .with_color(if dimmed {
                        with_alpha(stroke_col, 0.35)
                    } else {
                        stroke_col
                    })
                    .with_width(1.1),
            );
        }

        let badge = if card.width >= 136.0 {
            card_badge(target, t)
        } else {
            None
        };
        let badge_reserve = badge
            .as_ref()
            .map_or(6.0, |(tag, _)| tag.chars().count() as f32 * 6.4 + 20.0);
        let max_chars =
            (((card.width - 24.0 - badge_reserve).max(24.0) / 6.5).floor() as usize).max(4);
        let title_str = ellipsize(&target.display_name, max_chars);
        frame.fill_text(Text {
            content: title_str.clone(),
            position: Point::new(card.x + 24.0, card.center_y()),
            color: if dimmed {
                with_alpha(t.ink_muted, 0.55)
            } else {
                t.ink_primary
            },
            size: 10.5.into(),
            font: FONT_MONO,
            align_y: iced::alignment::Vertical::Center,
            shaping: shaping_for(&title_str),
            ..Text::default()
        });

        if let Some((tag, tag_col)) = badge {
            let tag_shaping = shaping_for(&tag);
            frame.fill_text(Text {
                content: tag,
                position: Point::new(card.x + card.width - 8.0, card.center_y()),
                color: if dimmed {
                    with_alpha(tag_col, 0.45)
                } else {
                    tag_col
                },
                size: 9.5.into(),
                font: FONT_MONO,
                align_x: iced::widget::text::Alignment::Right,
                align_y: iced::alignment::Vertical::Center,
                shaping: tag_shaping,
                ..Text::default()
            });
        }

        if let Some(sim) = &ctx.state.sim
            && let Some(prog) = sim.op_progress(&target.urn)
        {
            let bw = ((card.width - 4.0) * prog.clamp(0.0, 1.0)).max(2.0);
            frame.fill_rectangle(
                Point::new(card.x + 2.0, card.y + card.height - 3.0),
                Size::new(bw, 2.5),
                t.status_warn,
            );
        }
    }
}

pub(crate) fn draw_legend(
    frame: &mut Frame,
    size: Size,
    zoom: f32,
    mode_tag: &str,
    hint_toggle: &str,
    hovered_urn: Option<&str>,
    t: &MaterialTokens,
) {
    let mut line = format!(
        "{mode_tag}  ·  Blue: upstream  ·  Green: downstream  ·  {hint_toggle}  ·  Drag pan ({:.0}%)",
        zoom * 100.0
    );
    if let Some(u) = hovered_urn {
        line.push_str(&format!("  ·  {u}"));
    }
    let line_shaping = shaping_for(&line);
    frame.fill_text(Text {
        content: line,
        position: Point::new(16.0, (size.height - 17.0).max(8.0)),
        color: t.ink_muted,
        size: 10.5.into(),
        font: FONT_MONO,
        shaping: line_shaping,
        ..Text::default()
    });
}

pub(crate) fn card_badge(target: &TargetSnapshot, t: &MaterialTokens) -> Option<(String, Color)> {
    match target.status {
        TargetStatus::Drifted => Some(("DRIFT".into(), t.status_warn)),
        TargetStatus::Poisoned => Some(("ERR".into(), t.status_err)),
        TargetStatus::InFlight => Some(("SYNC".into(), t.status_warn)),
        TargetStatus::Converged | TargetStatus::Planned => {
            if target.monthly_cents > 0 {
                Some((
                    format!(
                        "${}.{:02}",
                        target.monthly_cents / 100,
                        target.monthly_cents % 100
                    ),
                    t.ink_muted,
                ))
            } else {
                short_wg_suffix(&target.urn).map(|ip| (ip.to_owned(), t.ink_muted))
            }
        }
    }
}

fn short_wg_suffix(urn: &str) -> Option<&'static str> {
    match urn {
        "wg.peer/node-ctrl" => Some("::1"),
        "wg.peer/node-vcs" => Some("::2"),
        "wg.peer/node-agent-harness" => Some("::3"),
        "wg.peer/node-observability" => Some("::4"),
        "wg.peer/node-cockpit" => Some("::20"),
        _ => None,
    }
}

pub(crate) fn ellipsize(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub(crate) fn card_status_color(status: TargetStatus, t: &MaterialTokens) -> Color {
    match status {
        TargetStatus::Converged => t.status_ok,
        TargetStatus::Planned => t.status_idle,
        TargetStatus::InFlight | TargetStatus::Drifted => t.status_warn,
        TargetStatus::Poisoned => t.status_err,
    }
}
