//! Visual FabricO11y host, custody, interactive blame, warnings, drift, and doctor telemetry cards.

use crate::model::Message;
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_MD, SPACE_SM, SPACE_XS};
use fabric_telemetry::{FabricBlame, FabricBundle, custody_lag, format_bytes_iec, mem_used_pct};
use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Color, Element, Length};

const BLAME_RESOURCES: [(&str, &str); 4] = [
    ("memory", "Memory"),
    ("cpu", "CPU"),
    ("swap", "Swap"),
    ("tmpfs", "Tmpfs"),
];

/// Compact Inspector card summarizing live FabricO11y PSI, memory/zram, custody, doctor, and warnings.
pub fn view_fabric_inspector_card<'a>(
    bundle: Option<&'a FabricBundle>,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let header_row = row![
        text("FABRIC O11Y")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted)
            .width(Length::Fill),
        button(
            text("Refresh")
                .font(FONT_MONO)
                .size(9)
                .color(tokens.ink_secondary)
        )
        .padding([2.0, 6.0])
        .style(tokens.secondary_btn())
        .on_press(Message::RefreshFabric),
    ]
    .align_y(Alignment::Center);

    let Some(b) = bundle else {
        return container(
            column![
                header_row,
                text("Awaiting FabricO11y...")
                    .font(FONT_MONO)
                    .size(10)
                    .color(tokens.ink_muted),
            ]
            .spacing(SPACE_XS),
        )
        .width(Length::Fill)
        .padding(SPACE_SM as f32)
        .style(tokens.steam_card())
        .into();
    };

    if !b.online && b.snapshot.is_none() {
        return container(
            column![
                header_row,
                text(b.error.as_deref().unwrap_or("Daemon offline"))
                    .font(FONT_MONO)
                    .size(10)
                    .color(tokens.status_warn),
            ]
            .spacing(SPACE_XS),
        )
        .width(Length::Fill)
        .padding(SPACE_SM as f32)
        .style(tokens.steam_card())
        .into();
    }

    let host = b.snapshot.as_ref().map_or("—", |s| s.hostname.as_str());
    let psi = b.snapshot.as_ref().map_or_else(
        || "—".into(),
        |s| {
            format!(
                "cpu {:.1} · io {:.1}",
                s.psi.cpu_some.avg10, s.psi.io_some.avg10
            )
        },
    );
    let ram = b.snapshot.as_ref().map_or_else(
        || "—".into(),
        |s| {
            let pct = mem_used_pct(&s.memory);
            let z = s.memory.zram.as_ref().map_or(String::new(), |z| {
                format!(" · {:.1}x zram", z.compression_ratio)
            });
            format!("{pct:.0}% used{z}")
        },
    );
    let custody = b.custody.as_ref().map_or_else(
        || "—".into(),
        |c| {
            format!(
                "{}/{} (lag {})",
                c.records,
                c.canonical_through,
                custody_lag(c)
            )
        },
    );
    let doctor = b.doctor.as_ref().map_or_else(
        || "—".into(),
        |d| format!("{} · {} FDs", format_bytes_iec(d.rss_bytes), d.open_fds),
    );
    let drift = b.drift.as_ref().map_or_else(
        || "—".into(),
        |d| format!("{} crit · {} warn", d.critical_count, d.warn_count),
    );

    let mut body = column![
        header_row,
        kv("Host", host, tokens),
        kv("PSI", &psi, tokens),
        kv("RAM", &ram, tokens),
        kv("Custody", &custody, tokens),
        kv("Collector", &doctor, tokens),
        kv("Drift", &drift, tokens),
    ]
    .spacing(SPACE_XS);

    if !b.warnings.is_empty() {
        let warn_text = format!("{} partial warning(s)", b.warnings.len());
        body = body.push(
            row![
                text("Warn")
                    .font(FONT_UI)
                    .size(10)
                    .color(tokens.status_warn)
                    .width(Length::Fixed(54.0)),
                text(warn_text)
                    .font(FONT_MONO)
                    .size(10)
                    .color(tokens.status_warn),
            ]
            .align_y(Alignment::Center),
        );
    }

    container(body)
        .width(Length::Fill)
        .padding(SPACE_SM as f32)
        .style(tokens.steam_card())
        .into()
}

/// Full visual telemetry panel in Tab 4 (`Logs`) and the FabricO11y Dashboard with interactive Blame
/// resource switcher (`Memory | CPU | Swap | Tmpfs`), partial warnings, Drift, and Doctor checks.
pub fn view_fabric_telemetry_panel<'a>(
    bundle: Option<&'a FabricBundle>,
    active_blame_resource: &'a str,
    active_blame: Option<&'a FabricBlame>,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let Some(b) = bundle else {
        return container(
            text("FabricO11y telemetry idle — click Refresh or pass `--fabric`.")
                .font(FONT_MONO)
                .size(11)
                .color(tokens.ink_muted),
        )
        .width(Length::Fill)
        .padding(SPACE_SM as f32)
        .style(tokens.steam_card())
        .into();
    };

    let mut switcher = row![].spacing(SPACE_XS).align_y(Alignment::Center);
    for (res_key, res_label) in BLAME_RESOURCES {
        let selected = active_blame_resource == res_key;
        let btn = button(text(res_label).font(FONT_MONO).size(10).color(if selected {
            tokens.ink_primary
        } else {
            tokens.ink_secondary
        }))
        .padding([2.0, 7.0])
        .style(tokens.row_btn(selected))
        .on_press(Message::SelectBlameResource(res_key.to_owned()));
        switcher = switcher.push(btn);
    }

    let blame_title = format!(
        "{} BLAME TOP CONSUMERS (fabric blame {active_blame_resource})",
        active_blame_resource.to_uppercase()
    );
    let mut blame_col = column![
        row![
            text(blame_title)
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted)
                .width(Length::Fill),
            switcher,
        ]
        .spacing(SPACE_SM)
        .align_y(Alignment::Center),
    ]
    .spacing(SPACE_XS);

    let shown_blame = active_blame
        .filter(|bl| bl.resource.is_empty() || bl.resource == active_blame_resource)
        .or_else(|| {
            (active_blame_resource == "memory")
                .then_some(b.blame_memory.as_ref())
                .flatten()
        });

    if let Some(blame) = shown_blame {
        blame_col = blame_col.push(
            text(blame.pressure_summary.as_str())
                .font(FONT_MONO)
                .size(11)
                .color(tokens.ink_secondary),
        );
        for entry in blame.entries.iter().take(5) {
            let amount = format_contribution(entry.contribution_value, &entry.unit_label);
            blame_col = blame_col.push(blame_bar_row(
                &entry.label,
                entry.share_pct,
                &amount,
                entry.slice.as_deref().unwrap_or("—"),
                tokens,
            ));
        }
    } else {
        blame_col = blame_col.push(
            text(format!(
                "No {active_blame_resource} blame attribution data yet"
            ))
            .font(FONT_MONO)
            .size(11)
            .color(tokens.ink_muted),
        );
    }

    let mut drift_col = column![
        text("FIVE PILLARS DRIFT & CUSTODY")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted)
    ]
    .spacing(SPACE_XS);

    if let Some(doc) = &b.doctor {
        let status_c = if doc.healthy
            && doc.fabrico11y_slice_confined
            && doc.tmp_files_created == 0
            && !doc.self_shedding_active
        {
            tokens.status_ok
        } else {
            tokens.status_warn
        };
        drift_col = drift_col.push(
            text(format!(
                "Doctor: {} · RSS {} / {} · {} FDs · /tmp FDs={} · slice_confined={} · shedding={}",
                if doc.healthy { "healthy" } else { "check" },
                format_bytes_iec(doc.rss_bytes),
                format_bytes_iec(doc.rss_budget_bytes),
                doc.open_fds,
                doc.tmp_files_created,
                doc.fabrico11y_slice_confined,
                doc.self_shedding_active
            ))
            .font(FONT_MONO)
            .size(11)
            .color(status_c),
        );
    }

    if let Some(drift) = &b.drift {
        for f in drift.findings.iter().take(5) {
            let col = match f.severity.as_str() {
                "critical" => tokens.status_err,
                "warn" => tokens.status_warn,
                _ => tokens.ink_secondary,
            };
            drift_col = drift_col.push(
                text(format!(
                    "[{}:{}] {} — {}",
                    f.severity, f.pillar, f.target, f.summary
                ))
                .font(FONT_MONO)
                .size(11)
                .color(col),
            );
        }
    }

    let mut panel = column![].spacing(SPACE_SM);
    if !b.warnings.is_empty() {
        let mut warn_col = column![
            text(format!("COLLECTOR WARNINGS ({})", b.warnings.len()))
                .font(FONT_UI)
                .size(10)
                .color(tokens.status_warn),
        ]
        .spacing(SPACE_XS);
        for w in b.warnings.iter().take(5) {
            warn_col = warn_col.push(
                text(format!("! {w}"))
                    .font(FONT_MONO)
                    .size(11)
                    .color(tokens.status_warn),
            );
        }
        panel = panel.push(
            container(warn_col)
                .width(Length::Fill)
                .padding(SPACE_SM as f32)
                .style(tokens.bordered_panel(true)),
        );
    }

    panel
        .push(
            container(blame_col)
                .width(Length::Fill)
                .padding(SPACE_MD as f32)
                .style(tokens.steam_card()),
        )
        .push(
            container(drift_col)
                .width(Length::Fill)
                .padding(SPACE_MD as f32)
                .style(tokens.steam_card()),
        )
        .into()
}

fn format_contribution(val: u64, unit_label: &str) -> String {
    if unit_label.is_empty() || unit_label.eq_ignore_ascii_case("bytes") {
        format_bytes_iec(val)
    } else {
        format!("{val} {unit_label}")
    }
}

fn blame_bar_row<'a>(
    label: &str,
    share_pct: f64,
    size_str: &str,
    slice: &str,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let pct = (share_pct.clamp(0.0, 100.0) / 100.0) as f32;
    let fill_w = (pct * 180.0).max(3.0);
    let rem_w = (180.0 - fill_w).max(0.0);
    let bar = row![
        container(space::horizontal())
            .width(Length::Fixed(fill_w))
            .height(Length::Fixed(8.0))
            .style(tokens.accent_bar(tokens.instrument_cool)),
        container(space::horizontal())
            .width(Length::Fixed(rem_w))
            .height(Length::Fixed(8.0))
            .style(tokens.accent_bar(tokens.border_subtle)),
    ];
    row![
        text(label.to_owned())
            .font(FONT_UI)
            .size(11)
            .color(tokens.ink_primary)
            .width(Length::Fixed(185.0)),
        bar,
        text(format!("{share_pct:>4.1}% · {size_str} · {slice}"))
            .font(FONT_MONO)
            .size(10)
            .color(tokens.ink_secondary),
    ]
    .spacing(SPACE_SM)
    .align_y(Alignment::Center)
    .into()
}

fn kv<'a>(k: &'static str, v: &str, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let val_col: Color = if v.contains("crit") && !v.starts_with('0') {
        tokens.status_err
    } else {
        tokens.ink_secondary
    };
    row![
        text(k)
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted)
            .width(Length::Fixed(54.0)),
        text(v.to_owned()).font(FONT_MONO).size(10).color(val_col),
    ]
    .align_y(Alignment::Center)
    .into()
}
