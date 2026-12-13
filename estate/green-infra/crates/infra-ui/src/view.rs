//! Canvas-first Cockpit workspace with a single sleek action ribbon and compact telemetry.

use crate::model::{AppState, CenterTab, ConfirmAction, Message};
use crate::snapshot::{TargetSnapshot, TargetStatus};
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view_chrome::{bottom_bar, top_bar};
use crate::view_context_menu::view_context_menu;
use crate::view_graph::TopologyCanvas;
use crate::view_inspector::view_inspector;
use crate::view_palette::view_palette;
use crate::view_sidebar::left_rail;
use crate::view_tabs::{logs_tab, manifest_tab, overview_tab};
use crate::view_telemetry::view_telemetry_strip;
use crate::widget_ids;
use iced::widget::{button, column, container, row, rule, scrollable, space, stack, text};
use iced::{Alignment, Color, Element, Length};

pub fn view_workspace<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let top = top_bar(state, tokens);
    let left = left_rail(state, tokens);
    let center = center_pane(state, tokens);

    let mut body_row = row![left, rule::vertical(1).style(tokens.hairline()), center]
        .height(Length::Fill)
        .width(Length::Fill);

    if state.inspector_open {
        body_row = body_row
            .push(rule::vertical(1).style(tokens.hairline()))
            .push(view_inspector(state, tokens));
    }

    let shell = column![
        top,
        rule::horizontal(1).style(tokens.hairline()),
        body_row,
        rule::horizontal(1).style(tokens.hairline()),
        bottom_bar(state, tokens),
    ];

    let base: Element<'a, Message> = container(shell)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(tokens.canvas_container())
        .into();

    if state.palette_open {
        stack![base, view_palette(state, tokens)].into()
    } else if let Some(menu) = &state.context_menu {
        stack![base, view_context_menu(state, menu, tokens)].into()
    } else {
        base
    }
}

fn center_pane<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let Some(target) = state.selected_target() else {
        return container(text("No cluster target available").color(tokens.ink_muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(SPACE_LG as f32)
            .into();
    };

    let ribbon = build_action_ribbon(state, target, tokens);
    let mut col = column![ribbon].spacing(SPACE_SM);

    if let Some(ConfirmAction::ReconcileTarget(urn)) = &state.confirm {
        col = col.push(
            container(
                row![
                    text(format!("Confirm dry-run reconcile for {urn}?"))
                        .font(FONT_MONO)
                        .size(11)
                        .color(tokens.ink_primary)
                        .width(Length::Fill),
                    button(text("Confirm (Enter)").font(FONT_MONO).size(11))
                        .padding([4.0, 9.0])
                        .style(tokens.primary_cta())
                        .on_press(Message::ConfirmExecute),
                    button(text("Cancel (Esc)").font(FONT_MONO).size(11))
                        .padding([4.0, 9.0])
                        .style(tokens.secondary_btn())
                        .on_press(Message::CancelConfirm),
                ]
                .spacing(SPACE_SM)
                .align_y(Alignment::Center),
            )
            .padding([SPACE_XS as f32, SPACE_MD as f32])
            .style(tokens.bordered_panel(true)),
        );
    }

    if let Some(banner) = state.busy_label.as_ref().or(state.status_banner.as_ref()) {
        col = col.push(
            text(banner.as_str())
                .font(FONT_MONO)
                .size(11)
                .color(tokens.status_warn),
        );
    }

    if let Some(app_svc) = state.apps.active_tab {
        col = col.push(crate::view_app_ui::view_service_app(state, app_svc, tokens));
    } else if state.active_tab == CenterTab::Graph {
        col = col
            .push(TopologyCanvas::view(state, tokens))
            .push(view_telemetry_strip(state, tokens));
    } else {
        let body = match state.active_tab {
            CenterTab::Overview => overview_tab(state, target, tokens),
            CenterTab::Manifest => manifest_tab(state, target, tokens),
            CenterTab::Logs => logs_tab(state, target, tokens),
            CenterTab::Graph => unreachable!(),
        };
        col = col.push(
            scrollable(body)
                .id(widget_ids::RUNBOOK_SCROLL)
                .height(Length::Fill),
        );
    }

    container(col)
        .id(widget_ids::CENTER_PANE)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding([SPACE_SM as f32, SPACE_MD as f32])
        .style(tokens.canvas_container())
        .into()
}

fn build_action_ribbon<'a>(
    state: &'a AppState,
    target: &'a TargetSnapshot,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let (primary_label, primary_msg) = if let Some(sim) = &state.sim {
        (
            if sim.playing { "Pause" } else { "Play" },
            Message::SimTogglePlay,
        )
    } else {
        ("Reconcile", Message::RequestReconcile)
    };
    let primary_cta = button(text(primary_label).font(FONT_UI).size(12))
        .padding([5.0, 12.0])
        .style(tokens.primary_cta())
        .on_press(primary_msg);

    let title_chip = row![
        text(clip_name(&target.display_name, 22))
            .font(FONT_UI)
            .size(14)
            .color(tokens.ink_primary),
        text(format!("[{}]", target.status.label()))
            .font(FONT_MONO)
            .size(11)
            .color(status_color(target.status, tokens)),
    ]
    .spacing(SPACE_XS)
    .align_y(Alignment::Center);

    let mut r = row![primary_cta, title_chip]
        .spacing(SPACE_SM)
        .align_y(Alignment::Center);

    if state.sim.is_some() {
        r = r
            .push(sim_btn("Step", Message::SimStep, tokens))
            .push(sim_btn("Drift", Message::SimInjectDrift, tokens))
            .push(sim_btn("Fault", Message::SimInjectFault, tokens))
            .push(sim_btn("Reset", Message::SimReset, tokens));
        if state.demo_mode {
            r = r.push(sim_btn("Exit Demo", Message::ExitDemo, tokens));
        }
    }

    let secondary_btn = if state.sim.is_some() {
        button(text("Probe Live IPv6").font(FONT_MONO).size(11))
            .padding([5.0, 9.0])
            .style(tokens.secondary_btn())
            .on_press(Message::TriggerDiff)
    } else {
        button(text("Diff").font(FONT_MONO).size(11))
            .padding([5.0, 9.0])
            .style(tokens.secondary_btn())
            .on_press(Message::TriggerDiff)
    };

    let view_btn = button(
        text(format!("View: {}", state.projection.label()))
            .font(FONT_MONO)
            .size(11)
            .color(tokens.ink_primary),
    )
    .padding([5.0, 9.0])
    .style(tokens.secondary_btn())
    .on_press(Message::ToggleProjection);

    r = r
        .push(space::horizontal())
        .push(secondary_btn)
        .push(view_btn);

    container(r)
        .width(Length::Fill)
        .height(Length::Fixed(44.0))
        .padding([0.0, SPACE_SM as f32])
        .align_y(iced::alignment::Vertical::Center)
        .style(tokens.steam_hero_band())
        .into()
}

fn sim_btn<'a>(
    label: &'static str,
    msg: Message,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    button(text(label).font(FONT_MONO).size(10))
        .padding([4.0, 7.0])
        .style(tokens.secondary_btn())
        .on_press(msg)
        .into()
}

fn status_color(status: TargetStatus, tokens: &MaterialTokens) -> Color {
    match status {
        TargetStatus::Converged => tokens.status_ok,
        TargetStatus::Planned => tokens.status_idle,
        TargetStatus::InFlight | TargetStatus::Drifted => tokens.status_warn,
        TargetStatus::Poisoned => tokens.status_err,
    }
}

fn clip_name(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
