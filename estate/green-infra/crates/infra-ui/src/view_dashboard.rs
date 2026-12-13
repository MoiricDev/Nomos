//! Service-oriented Cockpit Overview Dashboard (`All`, `ControlPlane`, `FabricO11y`, `Agent`, `WireGuard`, `Ci`, `VcsStorage`).

use crate::model::{AppState, CenterTab, Message};
use crate::services::DeployedService;
use crate::snapshot::{TargetSnapshot, TargetStatus, format_cents};
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view_dashboard_kpi::build_kpi_strip;
use crate::view_fabric::view_fabric_telemetry_panel;
use crate::view_tabs::{kv_row, selected_spec_card};
use fabric_telemetry::custody_lag;
use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Color, Element, Length};

pub fn overview_dashboard<'a>(
    state: &'a AppState,
    t: &'a TargetSnapshot,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let svc = state.active_service;
    let mut actions = row![
        button(
            text("1 Graph")
                .font(FONT_MONO)
                .size(10)
                .color(tokens.ink_primary)
        )
        .padding([4.0, 8.0])
        .style(tokens.secondary_btn())
        .on_press(Message::SelectTab(CenterTab::Graph)),
    ]
    .spacing(SPACE_XS);
    if svc != DeployedService::All {
        actions = actions.push(
            button(
                text("All Services")
                    .font(FONT_MONO)
                    .size(10)
                    .color(tokens.ink_primary),
            )
            .padding([4.0, 8.0])
            .style(tokens.secondary_btn())
            .on_press(Message::SelectService(DeployedService::All)),
        );
    }
    if svc == DeployedService::FabricO11y {
        actions = actions.push(
            button(
                text("Refresh FabricO11y")
                    .font(FONT_MONO)
                    .size(10)
                    .color(tokens.ink_primary),
            )
            .padding([4.0, 8.0])
            .style(tokens.secondary_btn())
            .on_press(Message::RefreshFabric),
        );
    }

    let header = row![
        column![
            text(format!(
                "SERVICE DASHBOARD · {}",
                svc.label().to_uppercase()
            ))
            .font(FONT_UI)
            .size(13)
            .color(tokens.ink_primary),
            text(svc.subtitle())
                .font(FONT_UI)
                .size(11)
                .color(tokens.ink_muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        actions,
    ]
    .align_y(Alignment::Center);

    let kpis = build_kpi_strip(state, t, svc, tokens);
    let service_panel = build_service_panel(state, svc, tokens);
    let spec_card = selected_spec_card(t, tokens);

    column![header, kpis, service_panel, spec_card]
        .spacing(SPACE_SM)
        .into()
}

fn build_service_panel<'a>(
    state: &'a AppState,
    svc: DeployedService,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    match svc {
        DeployedService::All => {
            let mut list = column![
                text("DEPLOYED SERVICES")
                    .font(FONT_UI)
                    .size(10)
                    .color(tokens.ink_muted),
            ]
            .spacing(SPACE_XS);
            for item in DeployedService::available_for(&state.snapshot.targets)
                .into_iter()
                .skip(1)
            {
                let (h, n, cents) = item.health_and_cost(&state.snapshot.targets);
                let col = if n > 0 && h == n {
                    tokens.status_ok
                } else {
                    tokens.status_warn
                };
                let row_el = row![
                    text("●").font(FONT_MONO).size(10).color(col),
                    text(item.label())
                        .font(FONT_UI)
                        .size(12)
                        .color(tokens.ink_primary)
                        .width(Length::Fixed(120.0)),
                    text(item.tag())
                        .font(FONT_MONO)
                        .size(10)
                        .color(tokens.accent)
                        .width(Length::Fixed(52.0)),
                    text(format!("{h}/{n} ok"))
                        .font(FONT_MONO)
                        .size(11)
                        .color(col)
                        .width(Length::Fixed(72.0)),
                    text(format_cents(cents))
                        .font(FONT_MONO)
                        .size(11)
                        .color(tokens.ink_secondary)
                        .width(Length::Fixed(76.0)),
                    text(item.subtitle())
                        .font(FONT_UI)
                        .size(10)
                        .color(tokens.ink_muted)
                        .width(Length::Fill),
                ]
                .spacing(SPACE_SM)
                .align_y(Alignment::Center);
                list = list.push(
                    button(row_el)
                        .width(Length::Fill)
                        .padding([5.0, 8.0])
                        .style(tokens.row_btn(false))
                        .on_press(Message::OpenServiceDashboard(item)),
                );
            }
            card_box(list.into(), tokens)
        }
        DeployedService::FabricO11y => {
            let ingest = state
                .sim
                .as_ref()
                .filter(|s| s.proof.obs_records_ingested > 0)
                .map_or_else(
                    || "Awaiting live probe custody ingest".into(),
                    |s| {
                        format!(
                            "{} records from {} origins · canonical lag={}",
                            s.proof.obs_records_ingested,
                            s.proof.obs_origins,
                            s.proof.obs_canonical_lag
                        )
                    },
                );
            let live_custody = state.fabric.as_ref().map_or_else(
                || "Awaiting host FabricO11y custody".into(),
                |f| match &f.custody {
                    Some(c) => format!(
                        "{}/{} rec (lag {}) · server {}",
                        c.canonical_through,
                        c.records,
                        custody_lag(c),
                        c.server_endpoint.as_deref().unwrap_or("loopback")
                    ),
                    None => f
                        .error
                        .clone()
                        .unwrap_or_else(|| "Host custody offline".into()),
                },
            );
            let mut body = column![
                text("NODE-OBSERVABILITY ([fd10:100::4]:17440)")
                    .font(FONT_UI)
                    .size(10)
                    .color(tokens.ink_muted),
                kv_row(
                    "Role",
                    "e2-small FabricO11y canonical server (no LLM/Drive secrets)".into(),
                    tokens
                ),
                kv_row(
                    "Storage",
                    "30 GiB pd-balanced /var/lib/fabrico11y (redb + ZSTD Parquet)".into(),
                    tokens
                ),
                kv_row(
                    "Pipeline",
                    "ctrl ::1, vcs ::2 ─▶ observability ::4 (wg0 :17440 TCP wire)".into(),
                    tokens
                ),
                kv_row("Live Custody", live_custody, tokens),
                kv_row("Mock Probe", ingest, tokens),
            ]
            .spacing(SPACE_XS);
            if state.fabric.is_some() {
                body = body.push(view_fabric_telemetry_panel(
                    state.fabric.as_ref(),
                    &state.active_blame_resource,
                    state.active_blame.as_ref(),
                    tokens,
                ));
            }
            card_box(body.into(), tokens)
        }
        DeployedService::Agent => {
            let bwrap = state
                .sim
                .as_ref()
                .map_or("—".into(), |s| s.proof.bwrap_verified.to_string());
            let lease_401 = state
                .sim
                .as_ref()
                .map_or("—".into(), |s| s.proof.lease_401_verified.to_string());
            info_card(
                "AGENT HARNESS ([fd10:100::3] · e2-micro Always Free)",
                vec![
                    (
                        "Isolation",
                        "/usr/bin/bwrap (--unshare-all --clearenv) · external_ipv6=false".into(),
                    ),
                    (
                        "Secrets",
                        "allow_llm_secrets=false · iam_roles=[] (brokered via node-ctrl)".into(),
                    ),
                    (
                        "Proof Gates",
                        format!("bwrap_ok={bwrap} · revoked_lease_401={lease_401}"),
                    ),
                ],
                tokens,
            )
        }
        DeployedService::WireGuard => {
            let mut col = column![
                text("WIREGUARD MESH (wg0 · fd10:100::/64 · MTU 1360)")
                    .font(FONT_UI)
                    .size(10)
                    .color(tokens.ink_muted),
            ]
            .spacing(SPACE_XS);
            for tg in state
                .snapshot
                .targets
                .iter()
                .filter(|x| x.group == crate::snapshot::TargetGroup::WireGuard)
            {
                let s_col = status_dot_col(tg.status, tokens);
                let btn_row = row![
                    text("●").font(FONT_MONO).size(10).color(s_col),
                    text(&tg.display_name)
                        .font(FONT_MONO)
                        .size(11)
                        .color(tokens.ink_primary)
                        .width(Length::Fixed(180.0)),
                    text(tg.endpoint.as_deref().unwrap_or("—"))
                        .font(FONT_MONO)
                        .size(11)
                        .color(tokens.instrument_cool)
                        .width(Length::Fill),
                ]
                .spacing(SPACE_SM);
                col = col.push(
                    button(btn_row)
                        .width(Length::Fill)
                        .padding([4.0, 6.0])
                        .style(tokens.row_btn(tg.urn == state.selected_urn))
                        .on_press(Message::SelectUrn(tg.urn.clone())),
                );
            }
            card_box(col.into(), tokens)
        }
        DeployedService::Ci => {
            let superseded = state
                .sim
                .as_ref()
                .map_or(0, |s| s.proof.spot_jobs_superseded);
            info_card(
                "SPOT CI RUNNER (node-ci-runner · e2-standard-4 · scale-to-0)",
                vec![
                    (
                        "Dispatch",
                        "node-ctrl cancels prior in-flight runs per ChangeId".into(),
                    ),
                    (
                        "Superseded",
                        format!("{superseded} superseding jobs verified in session"),
                    ),
                ],
                tokens,
            )
        }
        DeployedService::VcsStorage => {
            let (blobs, bundles, list_calls) = state.sim.as_ref().map_or((0, 0, 0), |s| {
                (
                    s.proof.packed_blobs,
                    s.proof.bundles_uploaded,
                    s.proof.drive_list_calls,
                )
            });
            info_card(
                "VCS & 20 TB DRIVE STORE ([fd10:100::2]:8081)",
                vec![
                    (
                        "Engine",
                        "Authoritative jj-lib + 20 GB pd-balanced SQLite WAL".into(),
                    ),
                    (
                        "Packed Store",
                        format!(
                            "{blobs} packed blobs · {bundles} Zstd bundles · files.list={list_calls}"
                        ),
                    ),
                ],
                tokens,
            )
        }
        DeployedService::ControlPlane => info_card(
            "CONTROL PLANE ([fd10:100::1]:8080 · e2-small)",
            vec![
                (
                    "Ingress",
                    "Sole cluster external IPv6 + WireGuard UDP :51820 hub".into(),
                ),
                (
                    "Credentials",
                    "Holds LLM keys solely via systemd LoadCredential=; 90s deadman rollback"
                        .into(),
                ),
            ],
            tokens,
        ),
        DeployedService::StorageMem => info_card(
            "HOST STORAGE & ZRAM POOLS",
            vec![(
                "Targets",
                format!(
                    "{} storage/zram units monitored",
                    svc.health_and_cost(&state.snapshot.targets).1
                ),
            )],
            tokens,
        ),
    }
}

fn info_card<'a>(
    title: &'static str,
    rows: Vec<(&'static str, String)>,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut col =
        column![text(title).font(FONT_UI).size(10).color(tokens.ink_muted)].spacing(SPACE_XS);
    for (k, v) in rows {
        col = col.push(kv_row(k, v, tokens));
    }
    card_box(col.into(), tokens)
}

fn card_box<'a>(child: Element<'a, Message>, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    container(child)
        .width(Length::Fill)
        .padding(SPACE_MD as f32)
        .style(tokens.steam_card())
        .into()
}

fn status_dot_col(status: TargetStatus, tokens: &MaterialTokens) -> Color {
    match status {
        TargetStatus::Converged => tokens.status_ok,
        TargetStatus::Planned => tokens.status_idle,
        TargetStatus::InFlight | TargetStatus::Drifted => tokens.status_warn,
        TargetStatus::Poisoned => tokens.status_err,
    }
}
