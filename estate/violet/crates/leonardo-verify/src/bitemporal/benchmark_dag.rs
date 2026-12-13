//! Deterministic `SupportDependencyDag` cohort generator and 12-barrier temporal SQL/Rust parity verification.

use super::benchmark::{CohortSplit, default_authority_policy, emit_assert};
use super::engine::TwoClockStore;
use super::extractor::{AuthoredEpisode, EpisodeQuery};
use super::types::{
    DEFAULT_ENCODER_HASH, EpistemicStatus, EventKind, MemoryEvent, MemoryQuery, QueryKind,
};
use crate::VerifyResult;

pub fn generate_support_cohort(split: CohortSplit) -> Vec<AuthoredEpisode> {
    let n = split.episode_pairs_per_family();
    let offset = match split {
        CohortSplit::Dev => 500,
        CohortSplit::Confirm => 4000,
    };
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        out.push(build_diamond_collapse_episode(split, offset + i));
        out.push(build_support_revision_episode(split, offset + i));
    }
    out
}

fn build_diamond_collapse_episode(split: CohortSplit, idx: usize) -> AuthoredEpisode {
    let ep = format!("{}-diamond-{idx}", split.as_str());
    let (p1, p2, q1, dec) = (format!("p1_{idx}"), format!("p2_{idx}"), format!("q1_{idx}"), format!("dec_{idx}"));
    let (mut typed, mut raw) = (Vec::new(), Vec::new());

    for (k, pid) in [&p1, &p2, &q1].into_iter().enumerate() {
        emit_assert(&mut typed, &mut raw, &format!("{ep}-f{k}"), pid, "prem", pid, "ok", 1, None, 2, "policy_engine", DEFAULT_ENCODER_HASH);
    }
    typed.push(MemoryEvent {
        event_id: format!("{ep}-dec"), tx_time: 2,
        kind: EventKind::AssertFact {
            assertion_id: dec.clone(), relation: "decision".into(), subject: ep.clone(), value: "allow".into(),
            valid_from: 1, valid_to: None, status: EpistemicStatus::Observed, authority_key: "policy_engine".into(),
            evidence_ref: "dec_init".into(), encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    });
    raw.push(format!("ASSERT tx=2 valid=1..inf src=policy_engine id={dec} rel=decision subj={ep} val=allow"));
    for (gid, prems) in [("gA", format!("{p1},{p2}")), ("gB", q1.clone())] {
        let pvec: Vec<String> = prems.split(',').map(str::to_string).collect();
        typed.push(MemoryEvent {
            event_id: format!("{ep}-{gid}"), tx_time: 2,
            kind: EventKind::AddSupportGroup {
                version_id: format!("v-{ep}-{gid}"), group_id: format!("{ep}-{gid}"), target_id: dec.clone(),
                rationale: "rule".into(), premises: pvec, valid_from: 1, valid_to: None,
                status: EpistemicStatus::Observed, authority_key: "policy_engine".into(),
            },
        });
        raw.push(format!("SUPPORT tx=2 valid=1..inf src=policy_engine group={ep}-{gid} ver=v-{ep}-{gid} target={dec} premises=[{prems}]"));
    }
    typed.push(MemoryEvent {
        event_id: format!("{ep}-w1"), tx_time: 5,
        kind: EventKind::WithdrawNode { version_id: format!("w1_{idx}"), node_id: p1.clone(), reason: "revoked".into(), valid_from: 5, valid_to: None, authority_key: "auditor".into() },
    });
    raw.push(format!("WITHDRAW tx=5 valid=5..inf src=auditor node={p1} ver=w1_{idx} reason=revoked"));
    typed.push(MemoryEvent {
        event_id: format!("{ep}-w2"), tx_time: 10,
        kind: EventKind::WithdrawNode { version_id: format!("w2_{idx}"), node_id: q1.clone(), reason: "expired".into(), valid_from: 10, valid_to: None, authority_key: "auditor".into() },
    });
    raw.push(format!("WITHDRAW tx=10 valid=10..inf src=auditor node={q1} ver=w2_{idx} reason=expired"));

    let q_live = |qid: &str, st: &str, ctrl: bool, av: i64, at: i64, exp: bool| EpisodeQuery {
        query_id: qid.to_string(), stratum: st.to_string(), is_control: ctrl,
        query: MemoryQuery { kind: QueryKind::IsLive, relation: "decision".into(), subject: ep.clone(), target_id: Some(dec.clone()), as_of_v: av, as_of_t: at, include_imagined: false, question_date: Some(at) },
        expected_value: Some(if exp { "live" } else { "inactive" }.to_string()), expected_live: Some(exp),
    };
    let queries = vec![
        q_live(&format!("{ep}-q1"), "last_support_collapse", false, 12, 15, false),
        q_live(&format!("{ep}-q2"), "historical_diamond_survival", false, 7, 15, true),
        q_live(&format!("{ep}-c1"), "no_future_before_w2", true, 12, 8, true),
        q_live(&format!("{ep}-c2"), "before_any_withdrawal", true, 3, 15, true),
    ];
    AuthoredEpisode { episode_id: ep, stratum: "diamond_collapse".into(), is_control: false, typed_events: typed, raw_lines: raw, queries }
}

fn build_support_revision_episode(split: CohortSplit, idx: usize) -> AuthoredEpisode {
    let ep = format!("{}-suprev-{idx}", split.as_str());
    let (p1, p2, deriv, unsup) = (format!("pa_{idx}"), format!("pb_{idx}"), format!("drv_{idx}"), format!("unsup_{idx}"));
    let (mut typed, mut raw) = (Vec::new(), Vec::new());

    emit_assert(&mut typed, &mut raw, &format!("{ep}-pa"), &p1, "prem", &p1, "ok", 1, None, 2, "policy_engine", DEFAULT_ENCODER_HASH);
    emit_assert(&mut typed, &mut raw, &format!("{ep}-pb"), &p2, "prem", &p2, "ok", 1, None, 2, "policy_engine", DEFAULT_ENCODER_HASH);
    typed.push(MemoryEvent {
        event_id: format!("{ep}-un"), tx_time: 2,
        kind: EventKind::AssertFact {
            assertion_id: unsup.clone(), relation: "decision".into(), subject: ep.clone(), value: "deny".into(),
            valid_from: 1, valid_to: None, status: EpistemicStatus::Observed, authority_key: "policy_engine".into(),
            evidence_ref: "un".into(), encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    });
    raw.push(format!("ASSERT tx=2 valid=1..inf src=policy_engine id={unsup} rel=decision subj={ep} val=deny"));
    typed.push(MemoryEvent {
        event_id: format!("{ep}-g1"), tx_time: 2,
        kind: EventKind::AddSupportGroup {
            version_id: format!("vg1_{idx}"), group_id: format!("g1_{idx}"), target_id: deriv.clone(),
            rationale: "init".into(), premises: vec![p1.clone()], valid_from: 1, valid_to: None,
            status: EpistemicStatus::Observed, authority_key: "policy_engine".into(),
        },
    });
    raw.push(format!("SUPPORT tx=2 valid=1..inf src=policy_engine group=g1_{idx} ver=vg1_{idx} target={deriv} premises=[{p1}]"));
    typed.push(MemoryEvent {
        event_id: format!("{ep}-wpa"), tx_time: 6,
        kind: EventKind::WithdrawNode { version_id: format!("wpa_{idx}"), node_id: p1.clone(), reason: "stale".into(), valid_from: 4, valid_to: None, authority_key: "auditor".into() },
    });
    raw.push(format!("WITHDRAW tx=6 valid=4..inf src=auditor node={p1} ver=wpa_{idx} reason=stale"));
    typed.push(MemoryEvent {
        event_id: format!("{ep}-cs"), tx_time: 12,
        kind: EventKind::CorrectSupportGroup {
            target_group_id: format!("g1_{idx}"), new_version_id: format!("vg1_{idx}_v2"), target_id: deriv.clone(),
            rationale: "regrounded".into(), premises: vec![p2.clone()], valid_from: 1, valid_to: None,
            status: EpistemicStatus::Observed, authority_key: "policy_engine".into(),
        },
    });
    raw.push(format!("CORRECT-SUPPORT tx=12 valid=1..inf src=policy_engine group=g1_{idx} ver=vg1_{idx}_v2 target={deriv} premises=[{p2}]"));

    let q_live = |qid: &str, st: &str, ctrl: bool, tid: &str, av: i64, at: i64, exp: bool| EpisodeQuery {
        query_id: qid.to_string(), stratum: st.to_string(), is_control: ctrl,
        query: MemoryQuery { kind: QueryKind::IsLive, relation: "decision".into(), subject: ep.clone(), target_id: Some(tid.to_string()), as_of_v: av, as_of_t: at, include_imagined: false, question_date: Some(at) },
        expected_value: Some(if exp { "live" } else { "inactive" }.to_string()), expected_live: Some(exp),
    };
    let queries = vec![
        q_live(&format!("{ep}-q1"), "backdated_support_repair", false, &deriv, 5, 15, true),
        q_live(&format!("{ep}-q2"), "zero_group_unsupported", false, &unsup, 5, 15, false),
        q_live(&format!("{ep}-c1"), "no_future_lt_tau_corr_sup", true, &deriv, 5, 10, false),
        q_live(&format!("{ep}-c2"), "before_pa_withdrawal", true, &deriv, 2, 10, true),
    ];
    AuthoredEpisode { episode_id: ep, stratum: "support_revision".into(), is_control: false, typed_events: typed, raw_lines: raw, queries }
}

#[allow(clippy::too_many_arguments)]
fn add_grp(
    store: &mut TwoClockStore,
    policy: &super::types::AuthorityPolicy,
    eid: &str,
    vid: &str,
    gid: &str,
    tid: &str,
    prems: Vec<String>,
    vf: i64,
    tx: i64,
) -> VerifyResult<()> {
    store.apply_event(
        &MemoryEvent {
            event_id: eid.to_string(),
            tx_time: tx,
            kind: EventKind::AddSupportGroup {
                version_id: vid.to_string(),
                group_id: gid.to_string(),
                target_id: tid.to_string(),
                rationale: "b12".into(),
                premises: prems,
                valid_from: vf,
                valid_to: None,
                status: EpistemicStatus::Observed,
                authority_key: "policy_engine".into(),
            },
        },
        policy,
    )?;
    Ok(())
}

/// Verify pure-Rust vs SQLite `sql_live_ids_as_of` across 12 alternating-group barriers (`{prev, left}`
/// / `{prev, right}`), a backdated support link fix at `tau_corr=20`, and `[[]]` vs `[]`.
pub fn verify_12_barrier_and_foundation_parity() -> VerifyResult<(bool, bool)> {
    let policy = default_authority_policy();
    let mut store = TwoClockStore::open_in_memory()?;

    for root in ["seed", "side_l", "side_r"] {
        add_grp(&mut store, &policy, &format!("e-{root}"), &format!("v-{root}"), &format!("g-{root}"), root, Vec::new(), 1, 1)?;
    }
    for d in 1..=12usize {
        let prev = if d == 1 { "seed".to_string() } else { format!("node_{}", d - 1) };
        let node = format!("node_{d}");
        add_grp(&mut store, &policy, &format!("e-gl-{d}"), &format!("vgl-{d}"), &format!("gl-{d}"), &node, vec![prev.clone(), "side_l".into()], 1, 1)?;
        add_grp(&mut store, &policy, &format!("e-gr-{d}"), &format!("vgr-{d}"), &format!("gr-{d}"), &node, vec![prev, "side_r".into()], 1, 1)?;
    }
    store.apply_event(
        &MemoryEvent {
            event_id: "w-seed".into(), tx_time: 10,
            kind: EventKind::WithdrawNode {
                version_id: "vw-seed".into(), node_id: "seed".into(), reason: "rev".into(),
                valid_from: 5, valid_to: None, authority_key: "auditor".into(),
            },
        },
        &policy,
    )?;
    store.apply_event(
        &MemoryEvent {
            event_id: "corr-n8".into(), tx_time: 20,
            kind: EventKind::CorrectSupportGroup {
                target_group_id: "gl-8".into(), new_version_id: "vgl-8-v2".into(), target_id: "node_8".into(),
                rationale: "bypass".into(), premises: vec!["side_l".into()], valid_from: 1, valid_to: None,
                status: EpistemicStatus::Observed, authority_key: "policy_engine".into(),
            },
        },
        &policy,
    )?;

    let mut b12_ok = true;
    for (v, t, n1_exp, n8_exp, n12_exp) in [(3, 5, true, true, true), (7, 15, false, false, false), (7, 25, false, true, true)] {
        let r = store.live_ids_as_of(v, t)?;
        let s = store.sql_live_ids_as_of(v, t)?;
        if r != s || r.contains("node_1") != n1_exp || r.contains("node_8") != n8_exp || r.contains("node_12") != n12_exp {
            b12_ok = false;
        }
    }

    add_grp(&mut store, &policy, "f-empty-grp", "vf-e", "gf-e", "explicit_foundation", Vec::new(), 1, 1)?;
    let rust_l = store.live_ids_as_of(2, 2)?;
    let sql_l = store.sql_live_ids_as_of(2, 2)?;
    let fnd_ok = rust_l == sql_l
        && rust_l.contains("explicit_foundation")
        && !rust_l.contains("never_grouped_zero_node");
    Ok((b12_ok, fnd_ok))
}
