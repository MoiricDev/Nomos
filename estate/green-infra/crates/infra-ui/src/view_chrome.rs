//! Unified top cockpit bar (`green-infra`, tabs, command search, mode/theme/inspector) and slim footer.

use crate::model::{AppState, CenterTab, Message};
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_MD, SPACE_SM, TOPBAR_HEIGHT};
use crate::widget_ids;
use green_reconciler::governor::PressureTier;
use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Color, Element, Length};

pub fn top_bar<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let brand = text("green-infra")
        .font(FONT_UI)
        .size(12)
        .color(tokens.ink_primary);

    let search_btn = button(
        text("/ Ctrl+K")
            .font(FONT_MONO)
            .size(10)
            .color(tokens.ink_muted),
    )
    .padding([4.0, 8.0])
    .style(tokens.secondary_btn())
    .on_press(Message::TogglePalette);

    let tabs = row![
        top_tab("1  Graph", CenterTab::Graph, state.active_tab, tokens),
        top_tab("2  Overview", CenterTab::Overview, state.active_tab, tokens),
        top_tab(
            "3  Runbook & Spec",
            CenterTab::Manifest,
            state.active_tab,
            tokens
        ),
        top_tab("4  Logs", CenterTab::Logs, state.active_tab, tokens),
    ]
    .spacing(2)
    .align_y(Alignment::Center);

    let (healthy, total) = state.health_summary();
    let health_color = if healthy == total {
        tokens.status_ok
    } else {
        tokens.status_warn
    };
    let health = text(format!("{healthy}/{total} ok"))
        .font(FONT_MONO)
        .size(11)
        .color(health_color);

    let (demo_label, demo_msg, demo_active) = if state.demo_mode {
        ("Demo: Live", Message::ExitDemo, true)
    } else if state.sim.is_some() {
        ("Mode: Sim", Message::ToggleSimMode, true)
    } else {
        ("Demo: Off", Message::StartFeatureDemo, false)
    };
    let sim_btn = button(
        text(demo_label)
            .font(FONT_MONO)
            .size(11)
            .color(if demo_active {
                tokens.accent
            } else {
                tokens.ink_secondary
            }),
    )
    .padding([4.0, 7.0])
    .style(tokens.secondary_btn())
    .on_press(demo_msg);

    let theme_btn = button(
        text(format!("Theme: {}", state.theme_mode.label()))
            .font(FONT_MONO)
            .size(11)
            .color(tokens.ink_secondary),
    )
    .padding([4.0, 7.0])
    .style(tokens.secondary_btn())
    .on_press(Message::ToggleTheme);

    let inspector_btn = button(text("Inspector").font(FONT_MONO).size(11).color(
        if state.inspector_open {
            tokens.ink_primary
        } else {
            tokens.ink_muted
        },
    ))
    .padding([4.0, 7.0])
    .style(tokens.row_btn(state.inspector_open))
    .on_press(Message::ToggleInspector);

    let bar = row![
        brand,
        search_btn,
        tabs,
        space::horizontal(),
        health,
        sim_btn,
        theme_btn,
        inspector_btn,
    ]
    .spacing(SPACE_SM)
    .align_y(Alignment::Center);

    container(bar)
        .id(widget_ids::TOPBAR)
        .width(Length::Fill)
        .height(Length::Fixed(TOPBAR_HEIGHT))
        .padding([0.0, SPACE_MD as f32])
        .align_y(iced::alignment::Vertical::Center)
        .style(tokens.rail_container())
        .into()
}

pub fn bottom_bar<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let (healthy, total) = state.health_summary();
    let dot_col = if healthy == total {
        tokens.status_ok
    } else {
        tokens.status_warn
    };
    let env = crate::app_tabs::current_environment(state);
    let mut status_summary = if let Some(sim) = &state.sim {
        let play_state = if sim.playing { "RUNNING" } else { "PAUSED" };
        format!(
            "ENV {} · {play_state} · {healthy}/{total} converged",
            env.tag()
        )
    } else if let Some((scene, _)) = &state.active_scene {
        format!("ENV {} · {scene} · {total} assets", env.tag())
    } else {
        format!(
            "ENV {} · {} · {healthy}/{total} ready",
            env.tag(),
            state.snapshot.project_id
        )
    };
    if let Some(app_svc) = state.apps.active_tab {
        let title = &state.apps.forwarder.route_for(app_svc).tab_title;
        status_summary.push_str(&format!(" · APP `{title}`"));
    }

    let dsl_btn = button(
        text("Rust DSL")
            .font(FONT_MONO)
            .size(10)
            .color(tokens.ink_secondary),
    )
    .padding([3.0, 8.0])
    .style(tokens.secondary_btn())
    .on_press(Message::ExportDsl);

    let gov_col = match state.ui_gov.tier() {
        PressureTier::Normal => tokens.status_ok,
        PressureTier::Elevated | PressureTier::High => tokens.status_warn,
        PressureTier::Critical => tokens.status_err,
    };
    let gov_chip = text(state.ui_gov.status_label(state.is_animating()))
        .font(FONT_MONO)
        .size(10)
        .color(gov_col);

    let bar = row![
        text("●").font(FONT_MONO).size(10).color(dot_col),
        text(status_summary)
            .font(FONT_MONO)
            .size(10)
            .color(tokens.ink_secondary),
        space::horizontal(),
        text("/ Palette · Right-drag Orbit · Right-click Menu · Q/E/R Camera")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted),
        space::horizontal(),
        gov_chip,
        dsl_btn,
    ]
    .spacing(SPACE_SM)
    .align_y(Alignment::Center);

    container(bar)
        .width(Length::Fill)
        .height(Length::Fixed(26.0))
        .padding([0.0, SPACE_MD as f32])
        .align_y(iced::alignment::Vertical::Center)
        .style(tokens.rail_container())
        .into()
}

fn top_tab<'a>(
    label: &'static str,
    tab: CenterTab,
    active: CenterTab,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let is_active = tab == active;
    let bar_col = if is_active {
        tokens.accent
    } else {
        Color::TRANSPARENT
    };
    let btn = button(text(label).font(FONT_MONO).size(11).color(if is_active {
        tokens.ink_primary
    } else {
        tokens.ink_muted
    }))
    .padding([5.0, 7.0])
    .style(tokens.steam_nav_btn(is_active))
    .on_press(Message::SelectTab(tab));

    let bar = container(space::horizontal())
        .width(Length::Fill)
        .height(Length::Fixed(2.0))
        .style(tokens.accent_bar(bar_col));

    column![btn, bar].width(Length::Shrink).into()
}
