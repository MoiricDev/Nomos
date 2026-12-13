//! Compact vector telemetry strip in simulation mode.

use crate::model::{AppState, Message};
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_XS, ThemeMode, with_alpha};
use fabric_telemetry::{FabricBundle, custody_lag, format_bytes_iec};
use iced::widget::canvas::{self, Cache, Canvas, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{column, container, space};
use iced::{Element, Length, Point, Rectangle, Renderer, Size, Theme};
use std::cell::RefCell;

pub fn view_telemetry_strip<'a>(
    state: &'a AppState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    if state.sim.is_none() && state.fabric.is_none() {
        return space::horizontal().height(0).into();
    }
    container(
        column![
            Canvas::new(TelemetryCanvas { state, tokens })
                .width(Length::Fill)
                .height(Length::Fixed(34.0)),
        ]
        .spacing(1),
    )
    .width(Length::Fill)
    .padding(SPACE_XS as f32)
    .style(tokens.bordered_panel(false))
    .into()
}

struct TelemetryCanvas<'a> {
    state: &'a AppState,
    tokens: &'a MaterialTokens,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TelemetryCacheKey {
    theme_mode: ThemeMode,
    size_bits: (u32, u32),
    sim_epoch: Option<u64>,
    sim_playing: bool,
    sim_rtt_len: usize,
    fabric_ts: Option<u64>,
    fabric_series_len: usize,
    fabric_online: Option<bool>,
}

#[derive(Default)]
struct TelemetryCacheState {
    cache: Cache,
    last_key: RefCell<Option<TelemetryCacheKey>>,
}

impl canvas::Program<Message> for TelemetryCanvas<'_> {
    type State = TelemetryCacheState;

    fn draw(
        &self,
        cs: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<Geometry> {
        let key = TelemetryCacheKey {
            theme_mode: self.state.theme_mode,
            size_bits: (bounds.width.to_bits(), bounds.height.to_bits()),
            sim_epoch: self.state.sim.as_ref().map(|s| s.state_epoch()),
            sim_playing: self.state.sim.as_ref().is_some_and(|s| s.playing),
            sim_rtt_len: self.state.sim.as_ref().map_or(0, |s| s.rtt_history.len()),
            fabric_ts: self
                .state
                .fabric
                .as_ref()
                .and_then(|f| f.snapshot.as_ref().map(|s| s.timestamp_unix_ms)),
            fabric_series_len: self
                .state
                .fabric
                .as_ref()
                .map_or(0, |f| f.metric_series.len()),
            fabric_online: self.state.fabric.as_ref().map(|f| f.online),
        };
        if cs.last_key.borrow().as_ref() != Some(&key) {
            cs.cache.clear();
            *cs.last_key.borrow_mut() = Some(key);
        }
        let geom = cs.cache.draw(renderer, bounds.size(), |frame| {
            if self.state.sim.is_none() && self.state.fabric.is_none() {
                return;
            }
            let half_w = (bounds.width - 18.0).max(40.0) * 0.5;
            let left_rect =
                Rectangle::new(Point::new(4.0, 2.0), Size::new(half_w, bounds.height - 4.0));
            let right_rect = Rectangle::new(
                Point::new(half_w + 14.0, 2.0),
                Size::new(half_w, bounds.height - 4.0),
            );

            if let Some(sim) = &self.state.sim {
                draw_convergence_curve(frame, left_rect, sim, self.tokens);
            } else if let Some(fabric) = &self.state.fabric {
                draw_fabric_mem_curve(frame, left_rect, fabric, self.tokens);
            }

            if let Some(sim) = self
                .state
                .sim
                .as_ref()
                .filter(|s| !s.rtt_history.is_empty())
            {
                draw_rtt_bars(frame, right_rect, sim, self.tokens);
            } else if let Some(fabric) = &self.state.fabric {
                draw_fabric_custody_health(frame, right_rect, fabric, self.tokens);
            } else if let Some(sim) = &self.state.sim {
                draw_rtt_bars(frame, right_rect, sim, self.tokens);
            }
        });
        vec![geom]
    }
}

fn draw_convergence_curve(
    frame: &mut Frame,
    rect: Rectangle,
    sim: &crate::simulator::SimulationEngine,
    t: &MaterialTokens,
) {
    let (conv, total) = sim.summary_converged();
    frame.fill_text(Text {
        content: format!("CONVERGENCE CURVE ({conv}/{total})"),
        position: rect.position(),
        color: t.ink_muted,
        size: 10.0.into(),
        font: FONT_UI,
        ..Text::default()
    });
    let top = rect.y + 15.0;
    let h = (rect.height - 17.0).max(8.0);
    frame.stroke(
        &Path::line(
            Point::new(rect.x, top + h),
            Point::new(rect.x + rect.width, top + h),
        ),
        Stroke::default()
            .with_color(t.border_subtle)
            .with_width(1.0),
    );
    let len = sim.convergence_history.len();
    if len >= 2 {
        let max_n = total.max(1) as f32;
        let path = Path::new(|b| {
            for (i, &val) in sim.convergence_history.iter().enumerate() {
                let x = rect.x + (i as f32 / (len - 1) as f32) * rect.width;
                let y = top + h - ((val as f32 / max_n).clamp(0.0, 1.0) * h);
                if i == 0 {
                    b.move_to(Point::new(x, y));
                } else {
                    b.line_to(Point::new(x, y));
                }
            }
        });
        frame.stroke(
            &path,
            Stroke::default().with_color(t.status_ok).with_width(2.0),
        );
    }
}

fn draw_rtt_bars(
    frame: &mut Frame,
    rect: Rectangle,
    sim: &crate::simulator::SimulationEngine,
    t: &MaterialTokens,
) {
    let header = match sim.proof.last_rtt_ms {
        Some(ms) => format!("LIVE IPv6 PROBE RTT ({ms} ms · files.list=0)"),
        None => "LIVE IPv6 PROBE RTT (awaiting probe)".into(),
    };
    frame.fill_text(Text {
        content: header,
        position: rect.position(),
        color: t.ink_muted,
        size: 10.0.into(),
        font: FONT_UI,
        ..Text::default()
    });
    let top = rect.y + 15.0;
    let h = (rect.height - 17.0).max(8.0);
    if sim.rtt_history.is_empty() {
        frame.fill_text(Text {
            content: "Click \"Probe Live IPv6\" to measure real loopback RTT".into(),
            position: Point::new(rect.x, top + h * 0.35),
            color: with_alpha(t.ink_muted, 0.8),
            size: 11.0.into(),
            font: FONT_MONO,
            ..Text::default()
        });
        return;
    }
    let max_ms = sim.rtt_history.iter().copied().max().unwrap_or(1).max(1) as f32;
    let count = sim.rtt_history.len().max(1);
    let slot_w = (rect.width / count as f32).max(4.0);
    let bar_w = (slot_w - 2.0).max(2.0);
    for (i, &ms) in sim.rtt_history.iter().enumerate() {
        let bar_h = ((ms as f32 / max_ms) * h).max(3.0);
        let x = rect.x + i as f32 * slot_w;
        let y = top + h - bar_h;
        frame.fill_rectangle(Point::new(x, y), Size::new(bar_w, bar_h), t.instrument_cool);
    }
}

fn draw_fabric_mem_curve(
    frame: &mut Frame,
    rect: Rectangle,
    fabric: &FabricBundle,
    t: &MaterialTokens,
) {
    let snap = fabric.snapshot.as_ref();
    let host = snap.map(|s| s.hostname.as_str()).unwrap_or("offline");
    let avail = snap
        .map(|s| format_bytes_iec(s.memory.mem_available_bytes))
        .unwrap_or_else(|| "—".into());
    let total = snap
        .map(|s| format_bytes_iec(s.memory.mem_total_bytes))
        .unwrap_or_else(|| "—".into());
    let psi = snap
        .map(|s| format!("{:.1}%", s.psi.cpu_some.avg10))
        .unwrap_or_else(|| "—".into());
    frame.fill_text(Text {
        content: format!("FABRICO11Y RAM AVAIL ({host} · {avail}/{total} · psi {psi})"),
        position: rect.position(),
        color: t.ink_muted,
        size: 10.0.into(),
        font: FONT_UI,
        ..Text::default()
    });
    let top = rect.y + 15.0;
    let h = (rect.height - 17.0).max(8.0);
    frame.stroke(
        &Path::line(
            Point::new(rect.x, top + h),
            Point::new(rect.x + rect.width, top + h),
        ),
        Stroke::default()
            .with_color(t.border_subtle)
            .with_width(1.0),
    );
    let len = fabric.metric_series.len();
    if len >= 2 {
        let min_raw = fabric
            .metric_series
            .iter()
            .map(|p| p.1)
            .fold(f64::INFINITY, f64::min);
        let max_raw = fabric
            .metric_series
            .iter()
            .map(|p| p.1)
            .fold(f64::NEG_INFINITY, f64::max);
        let pad = ((max_raw - min_raw) * 0.25).max(256.0 * 1024.0 * 1024.0);
        let min_v = (min_raw - pad).max(0.0);
        let span_v = ((max_raw + pad) - min_v).max(1.0);
        let path = Path::new(|b| {
            for (i, &(_ts, val)) in fabric.metric_series.iter().enumerate() {
                let x = rect.x + (i as f32 / (len - 1) as f32) * rect.width;
                let norm = ((val - min_v) / span_v).clamp(0.0, 1.0) as f32;
                let y = top + h - norm * h;
                if i == 0 {
                    b.move_to(Point::new(x, y));
                } else {
                    b.line_to(Point::new(x, y));
                }
            }
        });
        frame.stroke(
            &path,
            Stroke::default()
                .with_color(t.instrument_cool)
                .with_width(2.0),
        );
    } else if !fabric.online {
        frame.fill_text(Text {
            content: fabric
                .error
                .as_deref()
                .unwrap_or("Awaiting FabricO11y sample…")
                .into(),
            position: Point::new(rect.x, top + h * 0.2),
            color: with_alpha(t.ink_muted, 0.8),
            size: 10.5.into(),
            font: FONT_MONO,
            ..Text::default()
        });
    }
}

fn draw_fabric_custody_health(
    frame: &mut Frame,
    rect: Rectangle,
    fabric: &FabricBundle,
    t: &MaterialTokens,
) {
    let status = if fabric.online { "ONLINE" } else { "OFFLINE" };
    frame.fill_text(Text {
        content: format!("FABRICO11Y CUSTODY & HEALTH ({status})"),
        position: rect.position(),
        color: t.ink_muted,
        size: 10.0.into(),
        font: FONT_UI,
        ..Text::default()
    });
    let health_color =
        if !fabric.online || fabric.drift.as_ref().is_some_and(|d| d.critical_count > 0) {
            t.status_err
        } else if fabric.drift.as_ref().is_some_and(|d| d.warn_count > 0)
            || fabric.custody.as_ref().is_some_and(|c| custody_lag(c) > 0)
        {
            t.status_warn
        } else {
            t.status_ok
        };
    let (custody_str, custody_ratio) = match &fabric.custody {
        Some(c) => {
            let lag = custody_lag(c);
            let denom = c.highest_record_id.max(1) as f32;
            let ratio = (c.canonical_through as f32 / denom).clamp(0.0, 1.0);
            let lag_tag = if lag > 0 {
                format!(" (+{lag})")
            } else {
                String::new()
            };
            (
                format!("{}/{}{lag_tag}", c.canonical_through, c.records),
                ratio,
            )
        }
        None => ("—".into(), 0.0),
    };
    let zram_str = fabric
        .snapshot
        .as_ref()
        .and_then(|s| s.memory.zram.as_ref())
        .map(|z| format!("{:.1}x", z.compression_ratio))
        .unwrap_or_else(|| "—".into());
    let health_str = match &fabric.doctor {
        Some(d) => format!("{}/{}fd", format_bytes_iec(d.rss_bytes), d.open_fds),
        None => "—".into(),
    };
    let warn_str = match &fabric.drift {
        Some(d) => format!("w{} c{}", d.warn_count, d.critical_count),
        None => "—".into(),
    };
    let top = rect.y + 15.0;
    let h = (rect.height - 17.0).max(8.0);
    let bar_w = (rect.width * 0.16).clamp(36.0, 72.0);
    let bar_h = 6.0;
    let bar_y = top + (h - bar_h) * 0.5;
    frame.fill_rectangle(
        Point::new(rect.x, bar_y),
        Size::new(bar_w, bar_h),
        with_alpha(t.border_subtle, 0.7),
    );
    let fill_w = (bar_w * custody_ratio).max(if custody_ratio > 0.0 { 3.0 } else { 0.0 });
    if fill_w > 0.0 {
        frame.fill_rectangle(
            Point::new(rect.x, bar_y),
            Size::new(fill_w, bar_h),
            health_color,
        );
    }
    frame.fill_text(Text {
        content: format!("{custody_str} · zram {zram_str} · {health_str} · {warn_str}"),
        position: Point::new(rect.x + bar_w + 8.0, top + 1.0),
        color: t.ink_secondary,
        size: 10.5.into(),
        font: FONT_MONO,
        ..Text::default()
    });
}
