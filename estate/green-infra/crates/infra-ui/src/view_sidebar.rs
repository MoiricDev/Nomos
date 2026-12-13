//! Left Cockpit navigation rail (`ENVIRONMENTS` switcher, `SERVICES` filter & `APP TABS`).

use crate::app_tabs::{EnvironmentKind, current_environment};
use crate::model::{AppState, Message};
use crate::services::DeployedService;
use crate::snapshot::TargetStatus;
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, RAIL_WIDTH, SPACE_MD, SPACE_SM};
use crate::widget_ids;
use iced::widget::{button, column, container, row, rule, scrollable, space, text};
use iced::{Alignment, Color, Element, Length, padding};

pub fn left_rail<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let environments = build_environments_list(state, tokens);
    let services = build_services_list(state, tokens);
    let app_tabs = build_app_tabs_list(state, tokens);

    let rail = column![
        text("ENVIRONMENTS")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted),
        environments,
        rule::horizontal(1).style(tokens.hairline()),
        text("SERVICES")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted),
        services,
        rule::horizontal(1).style(tokens.hairline()),
        text("APP TABS")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted),
        scrollable(app_tabs)
            .id(widget_ids::APP_TABS_SCROLL)
            .height(Length::Fill),
    ]
    .spacing(SPACE_SM);

    container(rail)
        .id(widget_ids::LEFT_RAIL)
        .width(Length::Fixed(RAIL_WIDTH))
        .height(Length::Fill)
        .padding([SPACE_SM as f32, SPACE_MD as f32])
        .style(tokens.rail_container())
        .into()
}

fn build_environments_list<'a>(
    state: &'a AppState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let active = state.active_scene.as_ref().map(|(s, _)| s.as_str());
    let env = current_environment(state);
    let in_showcase = matches!(
        active,
        Some("campus-ha" | "payment-gateway" | "asset-gallery")
    );
    let mut rows = vec![
        env_row(
            EnvironmentKind::Live.label(),
            EnvironmentKind::Live.tag(),
            env == EnvironmentKind::Live && !in_showcase,
            Message::SwitchEnvironment(EnvironmentKind::Live),
            tokens,
        ),
        env_row(
            EnvironmentKind::Host.label(),
            EnvironmentKind::Host.tag(),
            env == EnvironmentKind::Host,
            Message::SwitchEnvironment(EnvironmentKind::Host),
            tokens,
        ),
        env_row(
            EnvironmentKind::Testing.label(),
            EnvironmentKind::Testing.tag(),
            env == EnvironmentKind::Testing && !in_showcase,
            Message::SwitchEnvironment(EnvironmentKind::Testing),
            tokens,
        ),
    ];
    if state.demo_mode || in_showcase {
        rows.extend([
            env_row(
                "campus-ha",
                "DEMO",
                active == Some("campus-ha"),
                Message::SwitchScene(Some("campus-ha".into())),
                tokens,
            ),
            env_row(
                "payment-gw",
                "DEMO",
                active == Some("payment-gateway"),
                Message::SwitchScene(Some("payment-gateway".into())),
                tokens,
            ),
            env_row(
                "asset-kit",
                "KIT",
                active == Some("asset-gallery"),
                Message::SwitchScene(Some("asset-gallery".into())),
                tokens,
            ),
        ]);
    }
    column(rows).spacing(2).into()
}

fn env_row<'a>(
    name: &'static str,
    tag: &'static str,
    selected: bool,
    msg: Message,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let bar = container(space::horizontal())
        .width(Length::Fixed(3.0))
        .height(Length::Fixed(14.0))
        .style(tokens.accent_bar(if selected {
            tokens.accent
        } else {
            Color::TRANSPARENT
        }));

    let content = row![
        bar,
        text(name)
            .font(FONT_UI)
            .size(11)
            .color(if selected {
                tokens.ink_primary
            } else {
                tokens.ink_secondary
            })
            .width(Length::Fill),
        text(tag).font(FONT_MONO).size(9).color(if selected {
            tokens.accent
        } else {
            tokens.ink_muted
        }),
    ]
    .spacing(5)
    .align_y(Alignment::Center);

    button(content)
        .width(Length::Fill)
        .padding([4.0, 5.0])
        .style(tokens.row_btn(selected))
        .on_press(msg)
        .into()
}

fn build_services_list<'a>(
    state: &'a AppState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let services = DeployedService::available_for(&state.snapshot.targets);
    let mut col = column![].spacing(2);
    for svc in services {
        let selected = state.active_service == svc && state.apps.active_tab.is_none();
        let (h, n, _) = svc.health_and_cost(&state.snapshot.targets);
        let dot_col = if n > 0 && h == n {
            tokens.status_ok
        } else {
            tokens.status_warn
        };
        let bar = container(space::horizontal())
            .width(Length::Fixed(3.0))
            .height(Length::Fixed(14.0))
            .style(tokens.accent_bar(if selected {
                tokens.accent
            } else {
                Color::TRANSPARENT
            }));

        let content = row![
            bar,
            text("●").font(FONT_MONO).size(8).color(dot_col),
            text(svc.label())
                .font(FONT_UI)
                .size(11)
                .color(if selected {
                    tokens.ink_primary
                } else {
                    tokens.ink_secondary
                })
                .width(Length::Fill),
            text(svc.tag()).font(FONT_MONO).size(9).color(if selected {
                tokens.accent
            } else {
                tokens.ink_muted
            }),
        ]
        .spacing(5)
        .align_y(Alignment::Center);

        col = col.push(
            button(content)
                .width(Length::Fill)
                .padding([3.5, 5.0])
                .style(tokens.row_btn(selected))
                .on_press(Message::SelectService(svc)),
        );
    }
    col.into()
}

fn build_app_tabs_list<'a>(
    state: &'a AppState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut col = column![env_row(
        "◈ Cockpit",
        "MAP",
        state.apps.active_tab.is_none(),
        Message::FocusCockpit,
        tokens,
    )]
    .spacing(2);

    for &svc in &state.apps.open_tabs {
        col = col.push(app_tab_row(state, svc, tokens));
    }

    let reopen = state.apps.reopenable_tabs(&state.snapshot.targets);
    if !reopen.is_empty() {
        col = col.push(rule::horizontal(1).style(tokens.hairline())).push(
            text("REOPEN UI")
                .font(FONT_MONO)
                .size(9)
                .color(tokens.ink_muted),
        );
        for svc in reopen {
            let route = state.apps.forwarder.route_for(svc);
            let label = format!("+ {}", route.tab_title);
            col = col.push(
                button(text(label).font(FONT_UI).size(10).color(tokens.ink_muted))
                    .width(Length::Fill)
                    .padding([3.0, 6.0])
                    .style(tokens.row_btn(false))
                    .on_press(Message::OpenAppTab(svc)),
            );
        }
    }

    container(col).padding(padding::right(10.0)).into()
}

fn app_tab_row<'a>(
    state: &'a AppState,
    svc: DeployedService,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let selected = state.apps.active_tab == Some(svc);
    let route = state.apps.forwarder.route_for(svc);
    let (h, n, _) = svc.health_and_cost(&state.snapshot.targets);
    let dot_col = if n > 0 && h == n {
        tokens.status_ok
    } else {
        tokens.status_warn
    };
    let bar = container(space::horizontal())
        .width(Length::Fixed(3.0))
        .height(Length::Fixed(14.0))
        .style(tokens.accent_bar(if selected {
            tokens.accent
        } else {
            Color::TRANSPARENT
        }));

    let open_btn = button(
        row![
            bar,
            text("●").font(FONT_MONO).size(8).color(dot_col),
            text(route.tab_title.as_str())
                .font(FONT_UI)
                .size(11)
                .color(if selected {
                    tokens.ink_primary
                } else {
                    tokens.ink_secondary
                })
                .width(Length::Fill),
            text(route.mode.badge())
                .font(FONT_MONO)
                .size(8)
                .color(if selected {
                    tokens.accent
                } else {
                    tokens.ink_muted
                }),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([3.5, 4.0])
    .style(tokens.row_btn(selected))
    .on_press(Message::OpenAppTab(svc));

    let close_btn = button(text("×").font(FONT_MONO).size(10).color(tokens.ink_muted))
        .padding([3.0, 5.0])
        .style(tokens.row_btn(false))
        .on_press(Message::CloseAppTab(svc));

    row![open_btn, close_btn]
        .spacing(2)
        .align_y(Alignment::Center)
        .into()
}

pub(crate) fn target_status_color(status: TargetStatus, tokens: &MaterialTokens) -> Color {
    match status {
        TargetStatus::Converged => tokens.status_ok,
        TargetStatus::Planned => tokens.status_idle,
        TargetStatus::InFlight | TargetStatus::Drifted => tokens.status_warn,
        TargetStatus::Poisoned => tokens.status_err,
    }
}

pub(crate) fn clip_sidebar_text(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
