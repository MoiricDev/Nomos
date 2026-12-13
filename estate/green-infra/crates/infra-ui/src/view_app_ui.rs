//! Browser-tab Service App UIs backed by the Governor UI Forwarder.

use crate::app_tabs::ServiceAction;
use crate::model::{AppState, Message};
use crate::services::DeployedService;
use crate::snapshot::{TargetGroup, TargetStatus};
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view_app_ui_ops::render_ops_service_body;
use crate::view_fabric::view_fabric_telemetry_panel;
use crate::view_tabs::kv_row;
use crate::widget_ids;
use iced::widget::{button, column, container, row, rule, scrollable, space, text};
use iced::{Alignment, Color, Element, Length};

pub fn view_service_app<'a>(
    state: &'a AppState,
    svc: DeployedService,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let route = state.apps.forwarder.route_for(svc);
    let badge_col = if route.mode.web_url().is_some() {
        tokens.accent
    } else {
        tokens.instrument_cool
    };

    let mut addr_bar = row![
        button(
            text("← Cockpit")
                .font(FONT_MONO)
                .size(10)
                .color(tokens.ink_primary)
        )
        .padding([4.0, 8.0])
        .style(tokens.secondary_btn())
        .on_press(Message::FocusCockpit),
        container(
            text(route.mode.badge())
                .font(FONT_MONO)
                .size(9)
                .color(badge_col)
        )
        .padding([3.0, 6.0])
        .style(tokens.bordered_panel(false)),
        container(
            text(route.mode.api_uri())
                .font(FONT_MONO)
                .size(10)
                .color(tokens.ink_secondary),
        )
        .padding([4.0, 8.0])
        .width(Length::Fill)
        .style(tokens.bordered_panel(false)),
        button(
            text(format!("PRI:{}", route.priority.label()))
                .font(FONT_MONO)
                .size(9)
                .color(tokens.ink_secondary),
        )
        .padding([4.0, 7.0])
        .style(tokens.secondary_btn())
        .on_press(Message::ServiceAction(ServiceAction::CycleRoutePriority(
            svc
        ))),
        button(
            text("↻ Probe")
                .font(FONT_MONO)
                .size(10)
                .color(tokens.ink_primary)
        )
        .padding([4.0, 8.0])
        .style(tokens.primary_cta())
        .on_press(Message::ProbeServiceApi(svc, true)),
    ]
    .spacing(SPACE_XS)
    .align_y(Alignment::Center);

    if let Some(url) = route.mode.web_url() {
        addr_bar = addr_bar.push(
            button(
                text("Open Web UI ↗")
                    .font(FONT_MONO)
                    .size(10)
                    .color(tokens.accent),
            )
            .padding([4.0, 8.0])
            .style(tokens.secondary_btn())
            .on_press(Message::OpenExternalUrl(url.to_owned())),
        );
    }

    let probe_banner = build_probe_banner(state, svc, route.api_methods.as_slice(), tokens);

    let body: Element<'a, Message> = match svc {
        DeployedService::ControlPlane => render_control_plane_app(state, tokens),
        DeployedService::FabricO11y => render_fabric_studio_app(state, tokens),
        DeployedService::WireGuard => render_wireguard_mesh_app(state, tokens),
        _ => render_ops_service_body(state, svc, tokens),
    };

    let content = column![
        addr_bar,
        probe_banner,
        rule::horizontal(1).style(tokens.hairline()),
        body
    ]
    .spacing(SPACE_SM);

    scrollable(content)
        .id(widget_ids::RUNBOOK_SCROLL)
        .height(Length::Fill)
        .into()
}

fn build_probe_banner<'a>(
    state: &'a AppState,
    svc: DeployedService,
    methods: &'a [String],
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let (verdict, col, summary, lat) = match state.apps.probe_for(svc) {
        Some(p) => {
            let c = if p.reachable {
                tokens.status_ok
            } else {
                tokens.status_warn
            };
            (
                p.verdict.as_str(),
                c,
                p.summary.clone(),
                format!("{} us", p.latency_us),
            )
        }
        None => (
            "SPEC",
            tokens.ink_muted,
            "Declarative API surface loaded (click Probe for live check)".into(),
            "—".into(),
        ),
    };

    let mut method_row = row![].spacing(4);
    for m in methods.iter().take(4) {
        method_row = method_row.push(
            container(
                text(m.as_str())
                    .font(FONT_MONO)
                    .size(9)
                    .color(tokens.ink_secondary),
            )
            .padding([2.0, 6.0])
            .style(tokens.bordered_panel(false)),
        );
    }

    container(
        column![
            row![
                text("●").font(FONT_MONO).size(9).color(col),
                text(format!("FORWARDER [{verdict}]"))
                    .font(FONT_MONO)
                    .size(10)
                    .color(col),
                text(summary)
                    .font(FONT_UI)
                    .size(11)
                    .color(tokens.ink_primary)
                    .width(Length::Fill),
                text(lat).font(FONT_MONO).size(10).color(tokens.ink_muted),
            ]
            .spacing(SPACE_XS)
            .align_y(Alignment::Center),
            method_row,
        ]
        .spacing(SPACE_XS),
    )
    .width(Length::Fill)
    .padding(SPACE_SM as f32)
    .style(tokens.steam_card())
    .into()
}

fn render_control_plane_app<'a>(
    state: &'a AppState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut routes_col = column![
        text("GOVERNOR UI FORWARDER ROUTES (MODULAR REGISTRY)")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted),
    ]
    .spacing(3);
    for r in state.apps.forwarder.all_routes() {
        let verdict = state
            .apps
            .probe_for(r.service)
            .map_or("IDLE", |p| p.verdict.as_str());
        let line = row![
            text(r.tab_title.as_str())
                .font(FONT_UI)
                .size(11)
                .color(tokens.ink_primary)
                .width(Length::Fixed(108.0)),
            text(r.mode.badge())
                .font(FONT_MONO)
                .size(9)
                .color(tokens.accent)
                .width(Length::Fixed(34.0)),
            text(r.mode.api_uri())
                .font(FONT_MONO)
                .size(10)
                .color(tokens.ink_secondary)
                .width(Length::Fill),
            text(format!("TTL {}ms", r.cache_ttl_ms))
                .font(FONT_MONO)
                .size(9)
                .color(tokens.ink_muted)
                .width(Length::Fixed(72.0)),
            button(
                text(r.priority.label())
                    .font(FONT_MONO)
                    .size(9)
                    .color(tokens.ink_primary)
            )
            .padding([2.0, 6.0])
            .style(tokens.secondary_btn())
            .on_press(Message::ServiceAction(ServiceAction::CycleRoutePriority(
                r.service
            ))),
            button(text(verdict).font(FONT_MONO).size(9).color(tokens.accent))
                .padding([2.0, 6.0])
                .style(tokens.row_btn(false))
                .on_press(Message::OpenAppTab(r.service)),
        ]
        .spacing(SPACE_XS)
        .align_y(Alignment::Center);
        routes_col = routes_col.push(line);
    }

    let mut leases_col = column![
        row![
            text("ZERO-TRUST BROKER LEASES")
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted)
                .width(Length::Fill),
            button(text("Mint Test Lease").font(FONT_MONO).size(10))
                .padding([4.0, 8.0])
                .style(tokens.primary_cta())
                .on_press(Message::ServiceAction(ServiceAction::MintTestLease)),
            button(text("Revoke Latest (401)").font(FONT_MONO).size(10))
                .padding([4.0, 8.0])
                .style(tokens.secondary_btn())
                .on_press(Message::ServiceAction(ServiceAction::RevokeLatestLease)),
        ]
        .spacing(SPACE_XS)
        .align_y(Alignment::Center),
    ]
    .spacing(SPACE_XS);

    if state.apps.leases.is_empty() {
        leases_col = leases_col.push(
            text("No synthetic leases issued yet — mint one to test 401 revocation.")
                .font(FONT_UI)
                .size(11)
                .color(tokens.ink_muted),
        );
    } else {
        for l in &state.apps.leases {
            let st_col = if l.active {
                tokens.status_ok
            } else {
                tokens.status_err
            };
            let st_txt = if l.active { "ACTIVE" } else { "REVOKED (401)" };
            leases_col = leases_col.push(
                row![
                    text("●").font(FONT_MONO).size(8).color(st_col),
                    text(format!("{} · {}", l.id, l.scope))
                        .font(FONT_MONO)
                        .size(11)
                        .color(tokens.ink_primary)
                        .width(Length::Fill),
                    text(st_txt).font(FONT_MONO).size(10).color(st_col),
                ]
                .spacing(SPACE_XS)
                .align_y(Alignment::Center),
            );
        }
    }

    let wasm_card = container(
        column![
            text("CONTROL PLANE & EMBEDDED WASM HEAD ([fd10:100::1]:8080)")
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted),
            kv_row(
                "Governor Tier",
                state.ui_gov.status_label(state.is_animating()),
                tokens
            ),
            kv_row(
                "QUIC RPC",
                "quinn-proto ALPN green-ctrl/1 on [fd10:100::1]:8443".into(),
                tokens
            ),
            kv_row(
                "WASM Web UI",
                "Embedded 184 KiB static WASM served at http://[::1]:8080/".into(),
                tokens
            ),
        ]
        .spacing(SPACE_XS),
    )
    .width(Length::Fill)
    .padding(SPACE_MD as f32)
    .style(tokens.steam_card());

    column![
        wasm_card,
        app_card(routes_col.into(), tokens),
        app_card(leases_col.into(), tokens),
    ]
    .spacing(SPACE_SM)
    .into()
}

fn render_fabric_studio_app<'a>(
    state: &'a AppState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let header = row![
        text("FABRICO11Y TELEMETRY & CUSTODY STUDIO")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted)
            .width(Length::Fill),
        button(text("↻ Collect Fabric").font(FONT_MONO).size(10))
            .padding([4.0, 8.0])
            .style(tokens.primary_cta())
            .on_press(Message::RefreshFabric),
    ]
    .align_y(Alignment::Center);

    let panel = view_fabric_telemetry_panel(
        state.fabric.as_ref(),
        &state.active_blame_resource,
        state.active_blame.as_ref(),
        tokens,
    );
    column![app_card(header.into(), tokens), panel]
        .spacing(SPACE_SM)
        .into()
}

fn render_wireguard_mesh_app<'a>(
    state: &'a AppState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut peers = column![
        text("WIREGUARD MESH PEERS (fd10:100::/64 · MTU 1360 · 80B OVERHEAD)")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted),
        kv_row(
            "Frame Budget",
            "16B WG + 48B IPv6/UDP + 1280B QUIC + 16B Poly1305 = 1360B".into(),
            tokens
        ),
    ]
    .spacing(SPACE_XS);

    for tg in state
        .snapshot
        .targets
        .iter()
        .filter(|t| t.group == TargetGroup::WireGuard)
    {
        let col = status_dot(tg.status, tokens);
        peers = peers.push(
            button(
                row![
                    text("●").font(FONT_MONO).size(9).color(col),
                    text(tg.display_name.as_str())
                        .font(FONT_MONO)
                        .size(11)
                        .color(tokens.ink_primary)
                        .width(Length::Fixed(180.0)),
                    text(tg.endpoint.as_deref().unwrap_or("—"))
                        .font(FONT_MONO)
                        .size(10)
                        .color(tokens.instrument_cool)
                        .width(Length::Fill),
                    space::horizontal(),
                    text(tg.status.label()).font(FONT_MONO).size(9).color(col),
                ]
                .spacing(SPACE_SM)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([4.0, 6.0])
            .style(tokens.row_btn(tg.urn == state.selected_urn))
            .on_press(Message::SelectUrn(tg.urn.clone())),
        );
    }
    app_card(peers.into(), tokens)
}

pub(crate) fn app_card<'a>(
    child: Element<'a, Message>,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    container(child)
        .width(Length::Fill)
        .padding(SPACE_MD as f32)
        .style(tokens.steam_card())
        .into()
}

pub(crate) fn status_dot(status: TargetStatus, tokens: &MaterialTokens) -> Color {
    match status {
        TargetStatus::Converged => tokens.status_ok,
        TargetStatus::Planned => tokens.status_idle,
        TargetStatus::InFlight | TargetStatus::Drifted => tokens.status_warn,
        TargetStatus::Poisoned => tokens.status_err,
    }
}
