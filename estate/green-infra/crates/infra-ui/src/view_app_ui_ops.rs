//! Manufactured Service App UI panels for `VcsStorage`, `Spot CI`, `Storage & Mem`, and `Agent`.

use crate::app_tabs::ServiceAction;
use crate::model::{AppState, Message};
use crate::services::DeployedService;
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_SM, SPACE_XS};
use crate::view_app_ui::{app_card, status_dot};
use crate::view_tabs::kv_row;
use iced::widget::{button, column, row, text};
use iced::{Alignment, Element, Length};

pub(crate) fn render_ops_service_body<'a>(
    state: &'a AppState,
    svc: DeployedService,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    match svc {
        DeployedService::VcsStorage => render_vcs_app(state, tokens),
        DeployedService::Ci => render_ci_app(state, tokens),
        DeployedService::StorageMem => render_storage_mem_app(state, tokens),
        DeployedService::Agent => render_agent_app(state, tokens),
        _ => app_card(
            text("Cockpit overview service")
                .font(FONT_UI)
                .size(11)
                .color(tokens.ink_muted)
                .into(),
            tokens,
        ),
    }
}

fn render_vcs_app<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let (blobs, bundles, list_calls) =
        state
            .sim
            .as_ref()
            .map_or((0u64, u64::from(state.apps.vcs_flushes), 0usize), |s| {
                (
                    s.proof.packed_blobs,
                    s.proof.bundles_uploaded + u64::from(state.apps.vcs_flushes),
                    s.proof.drive_list_calls,
                )
            });

    let top = column![
        row![
            text("VCS EXPLORER & 20 TB PACKED DRIVE STORE")
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted)
                .width(Length::Fill),
            button(text("Flush Zstd Bundle").font(FONT_MONO).size(10))
                .padding([4.0, 8.0])
                .style(tokens.primary_cta())
                .on_press(Message::ServiceAction(ServiceAction::FlushVcsBundle)),
        ]
        .align_y(Alignment::Center),
        kv_row(
            "WAL Engine",
            "Authoritative jj-lib + 20 GiB pd-balanced SQLite WAL".into(),
            tokens
        ),
        kv_row(
            "Packed Store",
            format!("{blobs} packed blobs · {bundles} Zstd bundles · files.list={list_calls}"),
            tokens
        ),
        kv_row(
            "HTTP Endpoint",
            "http://[::1]:8081 (/v1/stats, /v1/flush, /v1/blobs)".into(),
            tokens
        ),
    ]
    .spacing(SPACE_XS);

    let targets = matching_targets_card(
        "VCS & DRIVE TARGETS",
        state,
        DeployedService::VcsStorage,
        tokens,
    );
    column![app_card(top.into(), tokens), targets]
        .spacing(SPACE_SM)
        .into()
}

fn render_ci_app<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let superseded = state
        .sim
        .as_ref()
        .map_or(0, |s| s.proof.spot_jobs_superseded);
    let mut col = column![
        row![
            text("SPOT CI SUPERSEDING DISPATCHER")
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted)
                .width(Length::Fill),
            button(text("Dispatch Test Push").font(FONT_MONO).size(10))
                .padding([4.0, 8.0])
                .style(tokens.primary_cta())
                .on_press(Message::ServiceAction(ServiceAction::DispatchCiPush)),
        ]
        .align_y(Alignment::Center),
        kv_row(
            "Worker Class",
            "GCP Batch Spot e2-standard-4 (scale-to-0)".into(),
            tokens
        ),
        kv_row(
            "Cancel Policy",
            "Supersede prior RUNNING job per Jujutsu ChangeId".into(),
            tokens
        ),
        kv_row(
            "Sim Superseded",
            format!("{superseded} superseding jobs verified"),
            tokens
        ),
    ]
    .spacing(SPACE_XS);

    if !state.apps.ci_jobs.is_empty() {
        for j in state.apps.ci_jobs.iter().rev().take(6) {
            col = col.push(kv_row(
                "Job",
                format!("{} · {} · [{}]", j.job_id, j.change_id, j.status),
                tokens,
            ));
        }
    }
    let targets = matching_targets_card("CI RUNNER TARGETS", state, DeployedService::Ci, tokens);
    column![app_card(col.into(), tokens), targets]
        .spacing(SPACE_SM)
        .into()
}

fn render_storage_mem_app<'a>(
    state: &'a AppState,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut info = column![
        text("HOST STORAGE, ZRAM & KERNEL PSI CONSOLE")
            .font(FONT_UI)
            .size(10)
            .color(tokens.ink_muted),
    ]
    .spacing(SPACE_XS);
    if let Some(p) = state.apps.probe_for(DeployedService::StorageMem) {
        for (k, v) in &p.detail_lines {
            info = info.push(kv_row("Metric", format!("{k}: {v}"), tokens));
        }
    } else {
        info = info.push(
            text("Click Probe to read live /proc/meminfo & PSI counters.")
                .font(FONT_UI)
                .size(11)
                .color(tokens.ink_muted),
        );
    }
    let targets = matching_targets_card(
        "MOUNTS & ZRAM UNITS",
        state,
        DeployedService::StorageMem,
        tokens,
    );
    column![app_card(info.into(), tokens), targets]
        .spacing(SPACE_SM)
        .into()
}

fn render_agent_app<'a>(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
    let gate = if state.apps.sandbox_checked {
        "VERIFIED (--unshare-all)"
    } else {
        "UNCHECKED"
    };
    let col = column![
        row![
            text("ZERO-TRUST BWRAP AGENT HARNESS")
                .font(FONT_UI)
                .size(10)
                .color(tokens.ink_muted)
                .width(Length::Fill),
            button(text("Verify Sandbox Gate").font(FONT_MONO).size(10))
                .padding([4.0, 8.0])
                .style(tokens.primary_cta())
                .on_press(Message::ServiceAction(ServiceAction::VerifySandboxGate)),
        ]
        .align_y(Alignment::Center),
        kv_row("Sandbox", format!("/usr/bin/bwrap · gate={gate}"), tokens),
        kv_row(
            "Secrets",
            "allow_llm_secrets=false · iam_roles=[] (brokered leases)".into(),
            tokens
        ),
        kv_row(
            "Ingress",
            "external_ipv6=false (isolated private ULA only)".into(),
            tokens
        ),
    ]
    .spacing(SPACE_XS);

    let targets = matching_targets_card("AGENT UNITS", state, DeployedService::Agent, tokens);
    column![app_card(col.into(), tokens), targets]
        .spacing(SPACE_SM)
        .into()
}

fn matching_targets_card<'a>(
    title: &'static str,
    state: &'a AppState,
    svc: DeployedService,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let mut col = column![text(title).font(FONT_UI).size(10).color(tokens.ink_muted)].spacing(2);
    for t in state
        .snapshot
        .targets
        .iter()
        .filter(|x| svc.matches_target(x))
    {
        let dot_col = status_dot(t.status, tokens);
        col = col.push(
            button(
                row![
                    text("●").font(FONT_MONO).size(9).color(dot_col),
                    text(t.display_name.as_str())
                        .font(FONT_UI)
                        .size(11)
                        .color(tokens.ink_primary)
                        .width(Length::Fill),
                    text(t.kind_label.as_str())
                        .font(FONT_MONO)
                        .size(9)
                        .color(tokens.ink_muted),
                ]
                .spacing(SPACE_XS)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([3.5, 6.0])
            .style(tokens.row_btn(t.urn == state.selected_urn))
            .on_press(Message::SelectUrn(t.urn.clone())),
        );
    }
    app_card(col.into(), tokens)
}
