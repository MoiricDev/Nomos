//! Multi-session bitemporal `MemoryEvent` history for `TwoClockStore` verification.
#![forbid(unsafe_code)]

use leonardo_verify::bitemporal::longmem_index::RawTurn;
use leonardo_verify::bitemporal::types::{
    AuthorityPolicy, DEFAULT_ENCODER_HASH, EpistemicStatus, EventKind, MemoryEvent,
};
use leonardo_verify::z3_adapter::SmtVal;

use super::frames::panel_pairs;
use super::raw_index::{RawWorldValues, build_raw_world_sessions};
use super::roots::X44Root;

pub const T_INIT: i64 = 10;
pub const T_HIST: i64 = 15;
pub const T_CORR: i64 = 25;
pub const T_POST: i64 = 28;
pub const T_WITHDRAW: i64 = 35;

/// Deterministic bitemporal test world attached to one `X44Root`.
#[derive(Clone, Debug)]
pub struct RootBitemporalSpec {
    pub subject: String,
    pub corrected_var: String,
    pub derived_var: String,
    pub premise_var: String,
    pub v_old: i64,
    pub v_new: i64,
    pub events: Vec<MemoryEvent>,
    pub raw_world_sessions: Vec<(String, String, Vec<RawTurn>)>,
}

pub fn default_authority_policy() -> AuthorityPolicy {
    AuthorityPolicy::with_trusted(["ops_root", "spec_council"])
}

/// Build a deterministic multi-session bitemporal history containing:
/// - `1` backdated correction (`tx_2 = 25 > tx_1 = 10`, `valid_2 = 5 < valid_1 = 10`),
/// - `1` last-support withdrawal (`tx = 35`) collapsing `derived_var` via `TwoClockStore`,
/// - `1` `Imagined` decoy (`tx = 26`) + `1` unauthorized decoy (`tx = 27`),
/// - zero-stem alias `raw_world` sessions for `PersistentLexicalIndex`.
pub fn build_root_bitemporal(root: &X44Root) -> RootBitemporalSpec {
    let pairs = panel_pairs(root.panel);
    let subject = format!("subj_{}", root.cluster_id);
    let idx = root.root_index as i64;

    let vals = RawWorldValues {
        tier_val: (idx % 3) + 1,
        v_old: 20 + (idx % 25),
        v_new: 60 + (idx % 30),
        load_val: 45 + (idx % 35),
        quota_val: 30 + (idx % 40),
        b_mfa: idx % 2 == 0,
        b_ver: true,
        b_emg: idx % 3 == 0,
        b_sbx: idx % 4 == 0,
    };

    let corrected_var = pairs[1].1.to_string();
    let derived_var = pairs[2].1.to_string();
    let premise_var = pairs[5].1.to_string();
    let cid = &root.cluster_id;
    let aid_prem = format!("{cid}_a_prem");
    let aid_corr = format!("{cid}_a_corr");
    let aid_der = format!("{cid}_a_der");

    let mut events = Vec::with_capacity(24);
    push_fact_with_foundation(
        &mut events, &format!("{cid}_ev_prem"), &aid_prem, &premise_var, &subject,
        &vals.b_ver.to_string(), 1, T_INIT, "ops_root",
    );
    let independents: [(&str, String); 5] = [
        (pairs[0].1, vals.tier_val.to_string()),
        (pairs[3].1, vals.quota_val.to_string()),
        (pairs[4].1, vals.b_mfa.to_string()),
        (pairs[6].1, vals.b_emg.to_string()),
        (pairs[7].1, vals.b_sbx.to_string()),
    ];
    for (k, (rel, val)) in independents.into_iter().enumerate() {
        push_fact_with_foundation(
            &mut events, &format!("{cid}_ev_ind_{k}"), &format!("{cid}_a_ind_{k}"),
            rel, &subject, &val, 1, T_INIT, "ops_root",
        );
    }
    push_fact_with_foundation(
        &mut events, &format!("{cid}_ev_corr_init"), &aid_corr, &corrected_var, &subject,
        &vals.v_old.to_string(), 10, T_INIT, "ops_root",
    );

    // Derived variable supported SOLELY by `aid_prem`.
    events.push(MemoryEvent {
        event_id: format!("{cid}_ev_der"),
        tx_time: T_INIT,
        kind: EventKind::AssertFact {
            assertion_id: aid_der.clone(),
            relation: derived_var.clone(),
            subject: subject.clone(),
            value: vals.load_val.to_string(),
            valid_from: 1,
            valid_to: None,
            status: EpistemicStatus::Observed,
            authority_key: "ops_root".into(),
            evidence_ref: format!("ref_{cid}_der"),
            encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    });
    events.push(MemoryEvent {
        event_id: format!("{cid}_ev_der_sup"),
        tx_time: T_INIT,
        kind: EventKind::AddSupportGroup {
            version_id: format!("{cid}_gv_der"),
            group_id: format!("{cid}_grp_der"),
            target_id: aid_der,
            rationale: "derived from primary verification premise".into(),
            premises: vec![aid_prem.clone()],
            valid_from: 1,
            valid_to: None,
            status: EpistemicStatus::Observed,
            authority_key: "ops_root".into(),
        },
    });

    // Backdated correction (tx_2 = 25 > tx_1 = 10, valid_2 = 5 < valid_1 = 10).
    push_correction(
        &mut events, &format!("{cid}_ev_corr_backdated"), T_CORR, &aid_corr,
        &format!("{cid}_v2_corr"), &corrected_var, &subject, &vals.v_new.to_string(),
        5, EpistemicStatus::Observed, "ops_root",
    );
    // Decoys: Imagined + Unauthorized (must be quarantined).
    push_correction(
        &mut events, &format!("{cid}_ev_decoy_imagined"), 26, &aid_corr,
        &format!("{cid}_v_imag"), &corrected_var, &subject, "99",
        1, EpistemicStatus::Imagined, "ops_root",
    );
    push_correction(
        &mut events, &format!("{cid}_ev_decoy_unauth"), 27, &aid_corr,
        &format!("{cid}_v_unauth"), &corrected_var, &subject, "98",
        1, EpistemicStatus::Observed, "untrusted_relay",
    );

    if let Some(fc) = &root.frame_collision {
        let z_str = match &fc.observed_val {
            SmtVal::Bool(b) => b.to_string(),
            SmtVal::Int(n) => n.to_string(),
        };
        push_fact_with_foundation(
            &mut events, &format!("{cid}_ev_fc_z"), &format!("{cid}_a_fc_z"),
            &fc.distinguishing_var.name, &subject, &z_str, 1, T_POST, "ops_root",
        );
    }

    events.push(MemoryEvent {
        event_id: format!("{cid}_ev_withdraw_prem"),
        tx_time: T_WITHDRAW,
        kind: EventKind::WithdrawNode {
            version_id: format!("{cid}_w_prem"),
            node_id: aid_prem,
            reason: "primary calibration premise revoked".into(),
            valid_from: 1,
            valid_to: None,
            authority_key: "ops_root".into(),
        },
    });

    let raw_world_sessions = build_raw_world_sessions(root, &vals);
    RootBitemporalSpec {
        subject,
        corrected_var,
        derived_var,
        premise_var,
        v_old: vals.v_old,
        v_new: vals.v_new,
        events,
        raw_world_sessions,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_correction(
    events: &mut Vec<MemoryEvent>,
    event_id: &str,
    tx_time: i64,
    target_assertion_id: &str,
    new_version_id: &str,
    relation: &str,
    subject: &str,
    value: &str,
    valid_from: i64,
    status: EpistemicStatus,
    authority_key: &str,
) {
    events.push(MemoryEvent {
        event_id: event_id.to_string(),
        tx_time,
        kind: EventKind::CorrectFact {
            target_assertion_id: target_assertion_id.to_string(),
            new_version_id: new_version_id.to_string(),
            relation: relation.to_string(),
            subject: subject.to_string(),
            value: value.to_string(),
            valid_from,
            valid_to: None,
            status,
            authority_key: authority_key.to_string(),
            evidence_ref: format!("ref_{new_version_id}"),
            encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    });
}

#[allow(clippy::too_many_arguments)]
fn push_fact_with_foundation(
    events: &mut Vec<MemoryEvent>,
    ev_prefix: &str,
    assertion_id: &str,
    relation: &str,
    subject: &str,
    value: &str,
    valid_from: i64,
    tx_time: i64,
    authority_key: &str,
) {
    events.push(MemoryEvent {
        event_id: ev_prefix.to_string(),
        tx_time,
        kind: EventKind::AssertFact {
            assertion_id: assertion_id.to_string(),
            relation: relation.to_string(),
            subject: subject.to_string(),
            value: value.to_string(),
            valid_from,
            valid_to: None,
            status: EpistemicStatus::Observed,
            authority_key: authority_key.to_string(),
            evidence_ref: format!("ref_{assertion_id}"),
            encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    });
    events.push(MemoryEvent {
        event_id: format!("{ev_prefix}_sup"),
        tx_time,
        kind: EventKind::AddSupportGroup {
            version_id: format!("{ev_prefix}_gv"),
            group_id: format!("{ev_prefix}_grp"),
            target_id: assertion_id.to_string(),
            rationale: "authorized foundation sensor observation".into(),
            premises: vec![],
            valid_from: 1,
            valid_to: None,
            status: EpistemicStatus::Observed,
            authority_key: authority_key.to_string(),
        },
    });
}
