//! Deterministic `Dev` / `Confirm` DirectOneRelation cohort generator and paired statistics.

use super::extractor::{AuthoredEpisode, EpisodeQuery, render_interval};
use super::types::{
    AuthorityPolicy, DEFAULT_ENCODER_HASH, EpistemicStatus, EventKind, MemoryEvent, MemoryQuery,
    QueryKind,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CohortSplit {
    Dev,
    Confirm,
}

impl CohortSplit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Confirm => "confirm",
        }
    }

    pub(crate) fn episode_pairs_per_family(self) -> usize {
        match self {
            Self::Dev => 6,
            Self::Confirm => 24,
        }
    }
}

pub fn default_authority_policy() -> AuthorityPolicy {
    AuthorityPolicy::with_trusted(["badge_reader", "auditor", "policy_engine", "user", "assistant"])
}

pub fn generate_direct_cohort(split: CohortSplit) -> Vec<AuthoredEpisode> {
    let n = split.episode_pairs_per_family();
    let offset = match split {
        CohortSplit::Dev => 100,
        CohortSplit::Confirm => 2000,
    };
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        out.push(build_backdated_episode(split, offset + i, i % 2 == 0));
        out.push(build_swap_restore_episode(split, offset + i, i % 2 == 0));
    }
    out
}

pub(crate) fn push_noise(
    typed: &mut Vec<MemoryEvent>,
    raw: &mut Vec<String>,
    prefix: &str,
    count: usize,
    tx: i64,
) {
    let pad = "audit-heartbeat-ok_0123456789abcdef_";
    for j in 0..count {
        let body = format!("NOTE tx={tx} topic={prefix}_n{j} msg={pad}{pad}{pad}{pad}");
        raw.push(body.clone());
        typed.push(MemoryEvent {
            event_id: format!("{prefix}-noise-{j}"),
            tx_time: tx,
            kind: EventKind::IrrelevantNote { topic: format!("{prefix}_n{j}"), body, valid_from: tx },
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_assert(
    typed: &mut Vec<MemoryEvent>,
    raw: &mut Vec<String>,
    ev_id: &str,
    a_id: &str,
    rel: &str,
    subj: &str,
    val: &str,
    vf: i64,
    vt: Option<i64>,
    tx: i64,
    auth: &str,
    enc: &str,
) {
    typed.push(MemoryEvent {
        event_id: ev_id.to_string(),
        tx_time: tx,
        kind: EventKind::AssertFact {
            assertion_id: a_id.to_string(), relation: rel.to_string(), subject: subj.to_string(),
            value: val.to_string(), valid_from: vf, valid_to: vt, status: EpistemicStatus::Observed,
            authority_key: auth.to_string(), evidence_ref: ev_id.to_string(), encoder_hash: enc.to_string(),
        },
    });
    typed.push(MemoryEvent {
        event_id: format!("{ev_id}-fnd"),
        tx_time: tx,
        kind: EventKind::AddSupportGroup {
            version_id: format!("gv-{ev_id}"), group_id: format!("g-{a_id}"), target_id: a_id.to_string(),
            rationale: "foundation".to_string(), premises: Vec::new(), valid_from: vf, valid_to: vt,
            status: EpistemicStatus::Observed, authority_key: auth.to_string(),
        },
    });
    let rng = render_interval(vf, vt);
    raw.push(format!("ASSERT tx={tx} valid={rng} src={auth} id={a_id} enc={enc} rel={rel} subj={subj} val={val}"));
    raw.push(format!("SUPPORT tx={tx} valid={rng} src={auth} group=g-{a_id} ver=gv-{ev_id} target={a_id} premises=[]"));
}

fn build_backdated_episode(split: CohortSplit, idx: usize, with_heavy_noise: bool) -> AuthoredEpisode {
    let ep = format!("{}-backdate-{idx}", split.as_str());
    let subj = format!("door_{idx}");
    let (v_old, v_corr, v_later) = (format!("locked_{idx}"), format!("service_open_{idx}"), format!("sealed_{idx}"));
    let (a1, a2) = (format!("a1_{idx}"), format!("a2_{idx}"));
    let enc_corr = if idx.is_multiple_of(2) { "enc-v2" } else { DEFAULT_ENCODER_HASH };
    let (mut typed, mut raw) = (Vec::new(), Vec::new());

    emit_assert(&mut typed, &mut raw, &format!("{ep}-1"), &a1, "door_state", &subj, &v_old, 1, None, 2, "badge_reader", DEFAULT_ENCODER_HASH);
    emit_assert(&mut typed, &mut raw, &format!("{ep}-2"), &a2, "door_state", &subj, &v_later, 10, None, 6, "badge_reader", DEFAULT_ENCODER_HASH);
    typed.push(MemoryEvent {
        event_id: format!("{ep}-img"), tx_time: 7,
        kind: EventKind::AssertFact {
            assertion_id: format!("img_{idx}"), relation: "door_state".into(), subject: subj.clone(),
            value: "compromised".into(), valid_from: 1, valid_to: None, status: EpistemicStatus::Imagined,
            authority_key: "badge_reader".into(), evidence_ref: "hyp".into(), encoder_hash: enc_corr.into(),
        },
    });
    raw.push(format!("HYPOTHETICAL tx=7 valid=1..inf src=badge_reader id=img_{idx} rel=door_state subj={subj} val=compromised"));
    typed.push(MemoryEvent {
        event_id: format!("{ep}-rumor"), tx_time: 8,
        kind: EventKind::AssertFact {
            assertion_id: format!("rum_{idx}"), relation: "door_state".into(), subject: subj.clone(),
            value: "hijacked".into(), valid_from: 1, valid_to: None, status: EpistemicStatus::Observed,
            authority_key: "rumor_mill".into(), evidence_ref: "rumor".into(), encoder_hash: enc_corr.into(),
        },
    });
    raw.push(format!("ASSERT tx=8 valid=1..inf src=rumor_mill id=rum_{idx} rel=door_state subj={subj} val=hijacked"));
    typed.push(MemoryEvent {
        event_id: format!("{ep}-corr"), tx_time: 12,
        kind: EventKind::CorrectFact {
            target_assertion_id: a1.clone(), new_version_id: format!("{a1}_v2"), relation: "door_state".into(),
            subject: subj.clone(), value: v_corr.clone(), valid_from: 1, valid_to: Some(10),
            status: EpistemicStatus::Observed, authority_key: "auditor".into(), evidence_ref: "corr12".into(),
            encoder_hash: enc_corr.into(),
        },
    });
    raw.push(format!("CORRECT tx=12 valid=1..10 src=auditor target={a1} ver={a1}_v2 enc={enc_corr} rel=door_state subj={subj} val={v_corr}"));
    push_noise(&mut typed, &mut raw, &ep, if with_heavy_noise { 34 } else { 2 }, 13);

    let q_base = |qid: &str, stratum: &str, ctrl: bool, kind: QueryKind, av: i64, at: i64, exp: &str| EpisodeQuery {
        query_id: qid.to_string(), stratum: stratum.to_string(), is_control: ctrl,
        query: MemoryQuery { kind, relation: "door_state".into(), subject: subj.clone(), target_id: None, as_of_v: av, as_of_t: at, include_imagined: false, question_date: Some(at) },
        expected_value: Some(exp.to_string()), expected_live: Some(true),
    };
    let queries = vec![
        q_base(&format!("{ep}-q1"), "backdated_historical", false, QueryKind::AsOfValue, 4, 15, &v_corr),
        q_base(&format!("{ep}-q2"), "previous_corrected", false, QueryKind::PreviousValue, 14, 15, &v_corr),
        q_base(&format!("{ep}-c1"), "no_future_lt_tau_corr", true, QueryKind::AsOfValue, 4, 9, &v_old),
        q_base(&format!("{ep}-c2"), "current_after_corr", true, QueryKind::CurrentValue, 14, 15, &v_later),
    ];
    AuthoredEpisode { episode_id: ep, stratum: "backdated_correction".into(), is_control: false, typed_events: typed, raw_lines: raw, queries }
}

fn build_swap_restore_episode(split: CohortSplit, idx: usize, with_heavy_noise: bool) -> AuthoredEpisode {
    let ep = format!("{}-swap-{idx}", split.as_str());
    let (sa, sb) = (format!("slotA_{idx}"), format!("slotB_{idx}"));
    let (va, vb, vb_fix) = (format!("keyRed_{idx}"), format!("keyBlue_{idx}"), format!("keyGreen_{idx}"));
    let (mut typed, mut raw) = (Vec::new(), Vec::new());

    emit_assert(&mut typed, &mut raw, &format!("{ep}-a0"), &format!("sa0_{idx}"), "holder", &sa, &va, 2, None, 2, "badge_reader", DEFAULT_ENCODER_HASH);
    emit_assert(&mut typed, &mut raw, &format!("{ep}-b0"), &format!("sb0_{idx}"), "holder", &sb, &vb, 2, None, 2, "badge_reader", DEFAULT_ENCODER_HASH);
    for (suf, s, v, aid) in [("sa1", &sa, &vb, format!("sa1_{idx}")), ("sb1", &sb, &va, format!("sb1_{idx}"))] {
        emit_assert(&mut typed, &mut Vec::new(), &format!("{ep}-{suf}"), &aid, "holder", s, v, 5, None, 5, "auditor", DEFAULT_ENCODER_HASH);
    }
    raw.push(format!("SWAP tx=5 valid=5..inf src=auditor rel=holder a={sa} b={sb} ida=sa1_{idx} idb=sb1_{idx}"));
    emit_assert(&mut typed, &mut Vec::new(), &format!("{ep}-rest"), &format!("sa2_{idx}"), "holder", &sa, &va, 9, None, 9, "auditor", DEFAULT_ENCODER_HASH);
    raw.push(format!("RESTORE tx=9 valid=9..inf src=auditor rel=holder subj={sa} to_v=3 id=sa2_{idx}"));
    typed.push(MemoryEvent {
        event_id: format!("{ep}-corrB"), tx_time: 14,
        kind: EventKind::CorrectFact {
            target_assertion_id: format!("sb0_{idx}"), new_version_id: format!("sb0_{idx}_v2"),
            relation: "holder".into(), subject: sb.clone(), value: vb_fix.clone(),
            valid_from: 2, valid_to: Some(5), status: EpistemicStatus::Observed,
            authority_key: "auditor".into(), evidence_ref: "corrB14".into(), encoder_hash: "enc-v2".into(),
        },
    });
    raw.push(format!("CORRECT tx=14 valid=2..5 src=auditor target=sb0_{idx} ver=sb0_{idx}_v2 enc=enc-v2 rel=holder subj={sb} val={vb_fix}"));
    push_noise(&mut typed, &mut raw, &ep, if with_heavy_noise { 34 } else { 2 }, 15);

    let q_item = |qid: &str, st: &str, ctrl: bool, s: &str, av: i64, at: i64, exp: &str| EpisodeQuery {
        query_id: qid.to_string(), stratum: st.to_string(), is_control: ctrl,
        query: MemoryQuery { kind: QueryKind::AsOfValue, relation: "holder".into(), subject: s.to_string(), target_id: None, as_of_v: av, as_of_t: at, include_imagined: false, question_date: Some(at) },
        expected_value: Some(exp.to_string()), expected_live: Some(true),
    };
    let queries = vec![
        q_item(&format!("{ep}-q1"), "post_swap", false, &sa, 7, 16, &vb),
        q_item(&format!("{ep}-q2"), "post_restore", false, &sa, 11, 16, &va),
        q_item(&format!("{ep}-c1"), "no_future_swap_backdate", true, &sb, 3, 12, &vb),
        q_item(&format!("{ep}-c2"), "post_corr_pre_swap", true, &sb, 3, 16, &vb_fix),
    ];
    AuthoredEpisode { episode_id: ep, stratum: "swap_restore".into(), is_control: false, typed_events: typed, raw_lines: raw, queries }
}

/// Exact two-sided binomial sign-test p-value for paired wins vs losses.
pub fn exact_sign_test_p(wins: usize, losses: usize) -> f64 {
    let n = wins + losses;
    if n == 0 {
        return 1.0;
    }
    let k = wins.min(losses);
    let mut sum = 0.0;
    for i in 0..=k {
        sum += binom_pmf(n, i);
    }
    (2.0 * sum).min(1.0)
}

fn binom_pmf(n: usize, k: usize) -> f64 {
    let mut log_c = 0.0;
    for i in 0..k {
        log_c += ((n - i) as f64).ln() - ((i + 1) as f64).ln();
    }
    (log_c - (n as f64) * 2.0_f64.ln()).exp()
}
