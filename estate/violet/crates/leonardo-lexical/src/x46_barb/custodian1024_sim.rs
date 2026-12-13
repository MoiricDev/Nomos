//! Memory-event builder for `Custodian1024` worlds (`<= 350` LOC).
#![forbid(unsafe_code)]

use leonardo_verify::bitemporal::types::{
    DEFAULT_ENCODER_HASH, EpistemicStatus, EventKind, MemoryEvent,
};
use leonardo_verify::z3_adapter::SmtVal;

use crate::x44_study::worlds::{T_CORR, T_INIT, T_POST, T_WITHDRAW, WorldFrameCollisionSpec};

#[allow(clippy::too_many_arguments)]
pub(super) fn build_events(
    cid: &str,
    subj: &str,
    iv: &[&str; 4],
    bv: &[&str; 4],
    obs: [i64; 4],
    v_new: i64,
    bobs: [bool; 4],
    fc: Option<&WorldFrameCollisionSpec>,
) -> Vec<MemoryEvent> {
    let mut evs = Vec::with_capacity(24);
    let (aid_prem, aid_corr, aid_der) = (
        format!("{cid}_a_prem"),
        format!("{cid}_a_corr"),
        format!("{cid}_a_der"),
    );
    let assert_ev = |id: String, tx: i64, aid: &str, rel: &str, val: String, vf: i64| MemoryEvent {
        event_id: id,
        tx_time: tx,
        kind: EventKind::AssertFact {
            assertion_id: aid.into(),
            relation: rel.into(),
            subject: subj.into(),
            value: val,
            valid_from: vf,
            valid_to: None,
            status: EpistemicStatus::Observed,
            authority_key: "ops_root".into(),
            evidence_ref: format!("ref_{aid}"),
            encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    };
    let sup_ev =
        |id: String, tx: i64, vid: String, gid: String, tgt: &str, premises: Vec<String>| {
            MemoryEvent {
                event_id: id,
                tx_time: tx,
                kind: EventKind::AddSupportGroup {
                    version_id: vid,
                    group_id: gid,
                    target_id: tgt.into(),
                    rationale: "support".into(),
                    premises,
                    valid_from: 1,
                    valid_to: None,
                    status: EpistemicStatus::Observed,
                    authority_key: "ops_root".into(),
                },
            }
        };
    let corr_ev =
        |id: String, tx: i64, ver: &str, val: String, status: EpistemicStatus, auth: &str| {
            MemoryEvent {
                event_id: id,
                tx_time: tx,
                kind: EventKind::CorrectFact {
                    target_assertion_id: aid_corr.clone(),
                    new_version_id: ver.into(),
                    relation: iv[1].into(),
                    subject: subj.into(),
                    value: val,
                    valid_from: 1,
                    valid_to: None,
                    status,
                    authority_key: auth.into(),
                    evidence_ref: format!("ref_{ver}"),
                    encoder_hash: DEFAULT_ENCODER_HASH.into(),
                },
            }
        };
    evs.push(assert_ev(
        format!("{cid}_ev_prem"),
        T_INIT,
        &aid_prem,
        bv[1],
        bobs[1].to_string(),
        1,
    ));
    evs.push(sup_ev(
        format!("{cid}_ev_prem_sup"),
        T_INIT,
        format!("{cid}_gv_p"),
        format!("{cid}_gp_p"),
        &aid_prem,
        vec![],
    ));
    for (k, (r, v)) in [
        (iv[0], obs[0].to_string()),
        (iv[3], obs[3].to_string()),
        (bv[0], bobs[0].to_string()),
        (bv[2], bobs[2].to_string()),
        (bv[3], bobs[3].to_string()),
    ]
    .into_iter()
    .enumerate()
    {
        let aid = format!("{cid}_a_i{k}");
        evs.push(assert_ev(format!("{cid}_ev_i{k}"), T_INIT, &aid, r, v, 1));
        evs.push(sup_ev(
            format!("{cid}_ev_i{k}_sup"),
            T_INIT,
            format!("{cid}_gv_{k}"),
            format!("{cid}_gp_{k}"),
            &aid,
            vec![],
        ));
    }
    evs.push(assert_ev(
        format!("{cid}_ev_c0"),
        T_INIT,
        &aid_corr,
        iv[1],
        obs[1].to_string(),
        10,
    ));
    evs.push(sup_ev(
        format!("{cid}_ev_c0_sup"),
        T_INIT,
        format!("{cid}_gv_c0"),
        format!("{cid}_gp_c0"),
        &aid_corr,
        vec![],
    ));
    evs.push(assert_ev(
        format!("{cid}_ev_der"),
        T_INIT,
        &aid_der,
        iv[2],
        obs[2].to_string(),
        1,
    ));
    evs.push(sup_ev(
        format!("{cid}_ev_der_sup"),
        T_INIT,
        format!("{cid}_gv_der"),
        format!("{cid}_grp_der"),
        &aid_der,
        vec![aid_prem.clone()],
    ));
    evs.push(MemoryEvent {
        event_id: format!("{cid}_ev_cb"),
        tx_time: T_CORR,
        kind: EventKind::CorrectFact {
            target_assertion_id: aid_corr.clone(),
            new_version_id: format!("{cid}_v2"),
            relation: iv[1].into(),
            subject: subj.into(),
            value: v_new.to_string(),
            valid_from: 5,
            valid_to: None,
            status: EpistemicStatus::Observed,
            authority_key: "ops_root".into(),
            evidence_ref: format!("ref_{cid}_v2"),
            encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    });
    evs.push(corr_ev(
        format!("{cid}_ev_di"),
        26,
        &format!("{cid}_vi"),
        "99".into(),
        EpistemicStatus::Imagined,
        "ops_root",
    ));
    evs.push(corr_ev(
        format!("{cid}_ev_du"),
        27,
        &format!("{cid}_vu"),
        "98".into(),
        EpistemicStatus::Observed,
        "untrusted_relay",
    ));
    if let Some(f) = fc {
        let z_str = match &f.observed_val {
            SmtVal::Bool(b) => b.to_string(),
            SmtVal::Int(n) => n.to_string(),
        };
        let aid = format!("{cid}_a_fc");
        evs.push(assert_ev(
            format!("{cid}_ev_fc"),
            T_POST,
            &aid,
            &f.distinguishing_var.name,
            z_str,
            1,
        ));
        evs.push(sup_ev(
            format!("{cid}_ev_fc_sup"),
            T_POST,
            format!("{cid}_gv_fc"),
            format!("{cid}_gp_fc"),
            &aid,
            vec![],
        ));
    }
    evs.push(MemoryEvent {
        event_id: format!("{cid}_ev_w_prem"),
        tx_time: T_WITHDRAW,
        kind: EventKind::WithdrawNode {
            version_id: format!("{cid}_w_prem"),
            node_id: aid_prem,
            reason: "premise revoked".into(),
            valid_from: 1,
            valid_to: None,
            authority_key: "ops_root".into(),
        },
    });
    evs
}
