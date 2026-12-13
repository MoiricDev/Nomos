//! Right telemetry Inspector (`Ctrl+I`) with collapsible `ASSETS` inventory drawer.

use crate::model::{AppState, CenterTab, Message};
use crate::snapshot::{format_cents, human_display_name};
use crate::tokens::{
    FONT_MONO, FONT_UI, INSPECTOR_WIDTH, MaterialTokens, SPACE_MD, SPACE_SM, SPACE_XS,
};
use crate::view_sidebar::{clip_sidebar_text, target_status_color};
use iced::widget::{button, column, container, row, scrollable, space, text};
use iced::{Alignment, Color, Element, Length};

/// Collapsible right-hand dependency, assets, role & event inspector (`Ctrl+I`).
pub fn view_inspector<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let header = text("INSPECTOR  (Ctrl+I)")
        .font(FONT_UI)
        .size(10)
        .color(tokens.ink_muted);

    let Some(target) = state.selected_target() else {
        return container(column![
            header,
            text("No node selected").color(tokens.ink_muted)
        ])
        .id(crate::widget_ids::INSPECTOR_PANE)
        .width(Length::Fixed(INSPECTOR_WIDTH))
        .height(Length::Fill)
        .padding(SPACE_MD as f32)
        .style(tokens.rail_container())
        .into();
    };

    let cost_str = if target.monthly_cents > 0 {
        format_cents(target.monthly_cents)
    } else {
        "—".to_owned()
    };

    let selected_card = container(
        column![
            text("SELECTED")
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted),
            prop_line("Role", target.kind_label.as_str(), tokens),
            prop_line("Health", target.status.label(), tokens),
            prop_line("Rev", &format!("gen {}", target.generation), tokens),
            prop_line("Cost", &cost_str, tokens),
            prop_line(
                "Endpoint",
                target.endpoint.as_deref().unwrap_or("—"),
                tokens
            ),
            row![
                button(text("Runbook").font(FONT_MONO).size(10))
                    .padding([4.0, 8.0])
                    .style(tokens.secondary_btn())
                    .on_press(Message::SelectTab(CenterTab::Manifest)),
                button(text("Export DSL").font(FONT_MONO).size(10))
                    .padding([4.0, 8.0])
                    .style(tokens.secondary_btn())
                    .on_press(Message::ExportDsl),
            ]
            .spacing(SPACE_XS),
        ]
        .spacing(SPACE_XS),
    )
    .width(Length::Fill)
    .padding(SPACE_SM as f32)
    .style(tokens.steam_card());

    let assets_card = build_collapsible_assets(state, tokens);

    let flow_card = container(
        column![
            text("SIGNAL FLOW")
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted),
            neighbor_list("INBOUND", &target.upstream, tokens),
            neighbor_list("OUTBOUND", &target.downstream, tokens),
        ]
        .spacing(SPACE_SM),
    )
    .width(Length::Fill)
    .padding(SPACE_SM as f32)
    .style(tokens.steam_card());

    let activity_card = build_activity_card(state, target.urn.as_str(), tokens);
    let fabric_card = crate::view_fabric::view_fabric_inspector_card(state.fabric.as_ref(), tokens);

    let content = scrollable(
        column![
            header,
            selected_card,
            assets_card,
            fabric_card,
            flow_card,
            activity_card
        ]
        .spacing(SPACE_SM),
    );

    container(content)
        .id(crate::widget_ids::INSPECTOR_PANE)
        .width(Length::Fixed(INSPECTOR_WIDTH))
        .height(Length::Fill)
        .padding([SPACE_SM as f32, SPACE_MD as f32])
        .style(tokens.rail_container())
        .into()
}

fn build_collapsible_assets<'a>(
    state: &'a AppState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let visible = state.visible_targets();
    let arrow = if state.assets_expanded { "▾" } else { "▸" };
    let header_btn = button(
        row![
            text(format!("{arrow} ASSETS ({})", visible.len()))
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted)
                .width(Length::Fill),
            text(if state.assets_expanded {
                "HIDE"
            } else {
                "SHOW"
            })
            .font(FONT_MONO)
            .size(9)
            .color(tokens.accent),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([3.0, 4.0])
    .style(tokens.row_btn(state.assets_expanded))
    .on_press(Message::ToggleAssetsSection);

    let mut col = column![header_btn].spacing(SPACE_XS);
    if state.assets_expanded {
        for t in visible {
            let selected = t.urn == state.selected_urn;
            let bar = container(space::horizontal())
                .width(Length::Fixed(3.0))
                .height(Length::Fixed(13.0))
                .style(tokens.accent_bar(if selected {
                    tokens.accent
                } else {
                    Color::TRANSPARENT
                }));
            let r = row![
                bar,
                text("●")
                    .font(FONT_MONO)
                    .size(8)
                    .color(target_status_color(t.status, tokens)),
                text(clip_sidebar_text(&t.display_name, 22))
                    .font(FONT_UI)
                    .size(11)
                    .color(if selected {
                        tokens.ink_primary
                    } else {
                        tokens.ink_secondary
                    })
                    .width(Length::Fill),
            ]
            .spacing(5)
            .align_y(Alignment::Center);

            col = col.push(
                button(r)
                    .width(Length::Fill)
                    .padding([3.0, 4.0])
                    .style(tokens.row_btn(selected))
                    .on_press(Message::SelectUrn(t.urn.clone())),
            );
        }
    }

    container(col)
        .id(crate::widget_ids::ASSETS_DRAWER)
        .width(Length::Fill)
        .padding(SPACE_SM as f32)
        .style(tokens.steam_card())
        .into()
}

fn build_activity_card<'a>(
    state: &'a AppState,
    urn: &str,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut events_col = column![
        text("ACTIVITY")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted)
    ]
    .spacing(SPACE_XS);
    let matching: Vec<_> = state
        .snapshot
        .logs
        .iter()
        .filter(|l| l.urn == urn)
        .take(5)
        .collect();

    if matching.is_empty() {
        events_col = events_col.push(
            text("No recorded events yet")
                .font(FONT_UI)
                .size(11)
                .color(tokens.ink_muted),
        );
    } else {
        for entry in matching {
            events_col = events_col.push(
                column![
                    text(format!("{}  {}", entry.timestamp, entry.level))
                        .font(FONT_MONO)
                        .size(10)
                        .color(tokens.ink_muted),
                    text(entry.message.as_str())
                        .font(FONT_UI)
                        .size(11)
                        .color(tokens.ink_secondary),
                ]
                .spacing(1),
            );
        }
    }

    container(events_col)
        .width(Length::Fill)
        .padding(SPACE_SM as f32)
        .style(tokens.steam_card())
        .into()
}

fn prop_line<'a>(k: &'static str, v: &str, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    row![
        text(k)
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted)
            .width(Length::Fixed(56.0)),
        text(v.to_owned())
            .font(FONT_MONO)
            .size(10)
            .color(tokens.ink_secondary),
    ]
    .align_y(Alignment::Center)
    .into()
}

fn neighbor_list<'a>(
    title: &'static str,
    neighbors: &'a [String],
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut col = column![
        text(format!("{title} ({})", neighbors.len()))
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted)
    ]
    .spacing(2);

    if neighbors.is_empty() {
        col = col.push(text("—").font(FONT_MONO).size(11).color(tokens.ink_muted));
    } else {
        for urn in neighbors {
            let short = human_display_name(urn);
            col = col.push(
                button(
                    text(format!("-> {short}"))
                        .font(FONT_MONO)
                        .size(10)
                        .color(tokens.ink_secondary),
                )
                .width(Length::Fill)
                .padding([3.0, 5.0])
                .style(tokens.row_btn(false))
                .on_press(Message::SelectUrn(urn.clone())),
            );
        }
    }

    col.into()
}
