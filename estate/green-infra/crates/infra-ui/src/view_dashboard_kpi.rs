//! KPI strip cards for the Cockpit Overview Dashboard, preserving live FabricO11y custody
//! alongside simulated probe counters.

use crate::model::{AppState, Message};
use crate::services::DeployedService;
use crate::snapshot::{TargetSnapshot, format_cents, format_opt_drift, format_opt_ms};
use crate::tokens::{FONT_MONO, FONT_UI, MaterialTokens, SPACE_SM};
use fabric_telemetry::custody_lag;
use iced::widget::{column, container, row, text};
use iced::{Color, Element, Length};

pub(crate) fn build_kpi_strip<'a>(
    state: &'a AppState,
    t: &'a TargetSnapshot,
    svc: DeployedService,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    let (h, tot, svc_cents) = svc.health_and_cost(&state.snapshot.targets);
    let h_col = if tot > 0 && h == tot {
        tokens.status_ok
    } else {
        tokens.status_warn
    };
    let health_card = kpi_card(
        "HEALTH",
        format!("{h}/{tot} ok"),
        h_col,
        format!("{} · {}", state.snapshot.project_id, svc.tag()),
        tokens,
    );

    let (cost_val, cost_sub) = if svc == DeployedService::All {
        if state.snapshot.total_monthly_cents > 0 {
            (
                format_cents(state.snapshot.total_monthly_cents),
                format!("cap {}", format_cents(state.snapshot.budget_limit_cents)),
            )
        } else {
            ("—".into(), "self-hosted / local".into())
        }
    } else {
        (
            format_cents(svc_cents),
            format!(
                "of {} total",
                format_cents(state.snapshot.total_monthly_cents)
            ),
        )
    };
    let cost_card = kpi_card(
        "MONTHLY COST",
        cost_val,
        tokens.ink_primary,
        cost_sub,
        tokens,
    );

    let (proof_val, proof_col, proof_sub) = match &state.sim {
        Some(sim) if sim.proof.probes_run > 0 => (
            format!(
                "{} ms · bwrap={} · 401={}",
                sim.proof.last_rtt_ms.unwrap_or(0),
                sim.proof.bwrap_verified,
                sim.proof.lease_401_verified
            ),
            tokens.status_ok,
            format!(
                "files.list={} · wal={} fsync",
                sim.proof.drive_list_calls, sim.wal_fsyncs
            ),
        ),
        Some(sim) => (
            "—".into(),
            tokens.ink_muted,
            format!("wal={} fsync · awaiting probe", sim.wal_fsyncs),
        ),
        None => (
            format_opt_ms(t.latency_ms),
            tokens.ink_primary,
            format!("drift {}", format_opt_drift(t.drift_count)),
        ),
    };
    let proof_card = kpi_card("LIVE PROOF", proof_val, proof_col, proof_sub, tokens);

    let sim_probe = state
        .sim
        .as_ref()
        .filter(|s| s.proof.obs_records_ingested > 0);
    let (obs_val, obs_col, obs_sub) = match (sim_probe, &state.fabric) {
        (Some(sim), Some(f)) => {
            let live_rec = f.custody.as_ref().map_or("—".into(), |c| {
                format!("{}/{}", c.canonical_through, c.records)
            });
            let live_lag = f.custody.as_ref().map_or(0, custody_lag);
            let healthy = f.online && live_lag == 0 && sim.proof.obs_canonical_lag == 0;
            (
                format!("probe {} · live {live_rec}", sim.proof.obs_records_ingested),
                if healthy {
                    tokens.status_ok
                } else {
                    tokens.status_warn
                },
                format!(
                    "{} orig · probe lag {} · host lag {live_lag}",
                    sim.proof.obs_origins, sim.proof.obs_canonical_lag
                ),
            )
        }
        (Some(sim), None) => (
            format!(
                "{} rec · {} orig",
                sim.proof.obs_records_ingested, sim.proof.obs_origins
            ),
            tokens.status_ok,
            format!("[fd10:100::4]:17440 · lag {}", sim.proof.obs_canonical_lag),
        ),
        (None, Some(f)) => {
            let rec = f.custody.as_ref().map_or("—".into(), |c| {
                format!("{}/{}", c.canonical_through, c.records)
            });
            let host = f
                .snapshot
                .as_ref()
                .map_or("offline", |s| s.hostname.as_str());
            let lag = f.custody.as_ref().map_or(0, custody_lag);
            (
                rec,
                if f.online && lag == 0 {
                    tokens.status_ok
                } else {
                    tokens.status_warn
                },
                format!("host {host} · lag {lag}"),
            )
        }
        (None, None)
            if state
                .snapshot
                .targets
                .iter()
                .any(|x| x.urn.contains("node-observability")) =>
        {
            (
                "[fd10:100::4]:17440".into(),
                tokens.instrument_cool,
                "30 GiB pd-balanced receiver".into(),
            )
        }
        (None, None) => ("—".into(), tokens.ink_muted, "awaiting custody".into()),
    };
    let obs_card = kpi_card("FABRICO11Y", obs_val, obs_col, obs_sub, tokens);

    row![health_card, cost_card, proof_card, obs_card]
        .spacing(SPACE_SM)
        .width(Length::Fill)
        .into()
}

fn kpi_card<'a>(
    title: &'static str,
    val: String,
    val_col: Color,
    sub: String,
    tokens: &'a MaterialTokens,
) -> Element<'a, Message> {
    container(
        column![
            text(title).font(FONT_UI).size(9).color(tokens.ink_muted),
            text(val).font(FONT_MONO).size(12).color(val_col),
            text(sub).font(FONT_MONO).size(10).color(tokens.ink_muted),
        ]
        .spacing(2),
    )
    .width(Length::Fill)
    .padding(SPACE_SM as f32)
    .style(tokens.steam_card())
    .into()
}
