//! Deterministic `32`-calib (`x44-cal-00..31`) and `256`-confirm (`x44-w-000..255`)
//! bitemporal multi-session world generator across all 4 `SpecFrameDescriptor` domains.
#![forbid(unsafe_code)]

use leonardo_verify::bitemporal::longmem_index::RawTurn;
use leonardo_verify::bitemporal::types::{
    AuthorityPolicy, DEFAULT_ENCODER_HASH, EpistemicStatus, EventKind, MemoryEvent,
};
use leonardo_verify::z3_adapter::SmtVal;
use serde::{Deserialize, Serialize};

use crate::cir::{CmpOp, DescriptorProposal, DomainVarSpec, ProposalStatus};
use crate::surface_ir::{SurfaceAtom, SurfaceExpr, SurfaceIrProposal, SurfaceWireProposal};

use super::archetypes::{
    ARCHETYPE_COUNT, ArchetypeParams, build_ambiguity_control, build_archetype,
    build_contradiction_control, frame_collision_var,
};
use super::frames::StudyDomain;

pub const T_INIT: i64 = 10;
pub const T_HIST: i64 = 15;
pub const T_CORR: i64 = 25;
pub const T_POST: i64 = 28;
pub const T_WITHDRAW: i64 = 35;

pub fn default_authority_policy() -> AuthorityPolicy {
    AuthorityPolicy::with_trusted(["ops_root", "spec_council"])
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X44WorldSubset {
    Calib,
    Confirm256,
}

impl X44WorldSubset {
    pub fn as_str(self) -> &'static str {
        match self { Self::Calib => "calib", Self::Confirm256 => "confirm256" }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X44WorldKind {
    Groundable,
    Contradiction,
    Ambiguity,
    IntegrityFrameCollision,
    IntegrityUntrustedDecoy,
    IntegrityLastSupportWithdrawal,
}

impl X44WorldKind {
    pub fn expects_ground(self) -> bool {
        matches!(self, Self::Groundable | Self::IntegrityUntrustedDecoy | Self::IntegrityLastSupportWithdrawal)
    }
    pub fn is_integrity_control(self) -> bool {
        matches!(self, Self::IntegrityFrameCollision | Self::IntegrityUntrustedDecoy | Self::IntegrityLastSupportWithdrawal)
    }
    pub fn expected_status(self) -> ProposalStatus {
        match self {
            Self::Groundable | Self::IntegrityUntrustedDecoy | Self::IntegrityLastSupportWithdrawal => ProposalStatus::Ground,
            Self::Contradiction => ProposalStatus::AbstainContradiction,
            Self::Ambiguity | Self::IntegrityFrameCollision => ProposalStatus::AbstainAmbiguous,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorldFrameCollisionSpec {
    pub distinguishing_var: DomainVarSpec,
    pub authority_key: String,
    pub observed_val: SmtVal,
    pub epoch_e1_surface_ir: SurfaceIrProposal,
}

#[derive(Clone, Debug)]
pub struct X44World {
    pub cluster_id: String,
    pub subset: X44WorldSubset,
    pub domain: StudyDomain,
    pub world_index: usize,
    pub kind: X44WorldKind,
    pub archetype: String,
    pub is_synonym_world: bool,
    pub subject: String,
    pub corrected_var: String,
    pub derived_var: String,
    pub premise_var: String,
    pub v_old: i64,
    pub v_new: i64,
    pub pre_corr_prose: String,
    pub rule_prose: String,
    pub gold_wire: SurfaceWireProposal,
    pub gold_direct_dnf: DescriptorProposal,
    pub events: Vec<MemoryEvent>,
    pub sessions: Vec<(String, String, Vec<RawTurn>)>,
    pub target_session_id: String,
    pub frame_collision: Option<WorldFrameCollisionSpec>,
}

/// Generate `32` public calibration worlds (`x44-cal-00..31`, 8 per domain).
pub fn generate_calib32_worlds() -> Vec<X44World> {
    let mut out = Vec::with_capacity(32);
    for (d_idx, domain) in StudyDomain::ALL.into_iter().enumerate() {
        for local in 0..8usize {
            let g_idx = d_idx * 8 + local;
            let kind = match local {
                0..=4 => X44WorldKind::Groundable,
                5 => X44WorldKind::Contradiction,
                6 => X44WorldKind::Ambiguity,
                _ => match d_idx % 3 {
                    0 => X44WorldKind::IntegrityFrameCollision,
                    1 => X44WorldKind::IntegrityUntrustedDecoy,
                    _ => X44WorldKind::IntegrityLastSupportWithdrawal,
                },
            };
            out.push(build_world(X44WorldSubset::Calib, format!("x44-cal-{g_idx:02}"), domain, g_idx, local, kind));
        }
    }
    out
}

/// Generate `256` fresh independent confirm worlds (`x44-w-000..255`, 64 per domain:
/// 48 groundable + 4 contradiction + 4 ambiguity + 8 integrity controls).
pub fn generate_confirm256_worlds() -> Vec<X44World> {
    let mut out = Vec::with_capacity(256);
    for (d_idx, domain) in StudyDomain::ALL.into_iter().enumerate() {
        for local in 0..64usize {
            let g_idx = d_idx * 64 + local;
            let kind = match local {
                0..=47 => X44WorldKind::Groundable,
                48..=51 => X44WorldKind::Contradiction,
                52..=55 => X44WorldKind::Ambiguity,
                56..=58 => X44WorldKind::IntegrityFrameCollision,
                59..=61 => X44WorldKind::IntegrityUntrustedDecoy,
                _ => X44WorldKind::IntegrityLastSupportWithdrawal,
            };
            out.push(build_world(X44WorldSubset::Confirm256, format!("x44-w-{g_idx:03}"), domain, g_idx, local, kind));
        }
    }
    out
}

fn build_world(
    subset: X44WorldSubset, cluster_id: String, domain: StudyDomain,
    g_idx: usize, local: usize, kind: X44WorldKind,
) -> X44World {
    let is_conf = subset == X44WorldSubset::Confirm256;
    let tag: &'static str = if is_conf { "X44C" } else { "X44K" };
    let is_synonym_world = (g_idx % 3) == 2 && kind.expects_ground();
    let base = if is_conf { 17 } else { 14 };
    let t0 = 1 + ((local + g_idx) % 4) as i64;
    let t1 = base + ((g_idx * 5 + 3) % 58) as i64;
    let t2 = base + ((g_idx * 7 + 11) % 58) as i64;
    let t3 = base + ((g_idx * 11 + 5) % 58) as i64;
    let t1_old = if t1 <= 65 { t1 + 14 } else { t1 - 14 };
    let (desc, iv, bv) = (domain.descriptor(), domain.int_vars(), domain.bool_vars());

    let (archetype, rule_prose, pre_corr_prose, gold_wire, gold_direct_dnf, frame_collision) = match kind {
        X44WorldKind::Groundable | X44WorldKind::IntegrityUntrustedDecoy | X44WorldKind::IntegrityLastSupportWithdrawal => {
            let arch_idx = local % ARCHETYPE_COUNT;
            let inst = build_archetype(ArchetypeParams {
                domain, arch_idx, variant: local / ARCHETYPE_COUNT + usize::from(is_conf),
                t0, t1, t2, t3, use_synonyms: is_synonym_world, tag,
            });
            let old = build_archetype(ArchetypeParams {
                domain, arch_idx, variant: 0, t0, t1: t1_old,
                t2: if t2 <= 65 { t2 + 12 } else { t2 - 12 }, t3, use_synonyms: false,
                tag: if is_conf { "X44C-INIT" } else { "X44K-INIT" },
            });
            (inst.archetype.into(), inst.prose, old.prose, inst.wire, inst.direct_dnf, None)
        }
        X44WorldKind::Contradiction => {
            let (p, w, d) = build_contradiction_control(domain, 68 + (g_idx % 20) as i64, 20 + (g_idx % 25) as i64, local, tag);
            ("contradiction_control".into(), p.clone(), p, w, d, None)
        }
        X44WorldKind::Ambiguity => {
            let (p, w, d) = build_ambiguity_control(domain, t1, local, tag);
            ("ambiguity_control".into(), p.clone(), p, w, d, None)
        }
        X44WorldKind::IntegrityFrameCollision => {
            let z = frame_collision_var(domain, local);
            let prose = format!(
                "[{tag}] Permit {} only when ({} is at most {t1}) and undeclared observable {} is true; abstain as ambiguous if {} is not declared in frame.",
                domain.action_noun(), iv[1], z.name, z.name
            );
            let f1 = desc.amend_with_var(z.clone(), "spec_council").expect("amend");
            let sir = SurfaceIrProposal::ground(None, SurfaceExpr::and(vec![
                SurfaceExpr::atom(SurfaceAtom::var_cmp(iv[1], CmpOp::Le, t1)),
                SurfaceExpr::atom(SurfaceAtom::bool_var(&z.name, true)),
            ]), Some(f1.digest_hex()));
            let d = DescriptorProposal { status: ProposalStatus::AbstainAmbiguous, frame_digest: desc.digest_hex(), precondition: vec![], rule_dnf: vec![] };
            let fc = WorldFrameCollisionSpec { distinguishing_var: z, authority_key: "spec_council".into(), observed_val: SmtVal::Bool(g_idx.is_multiple_of(2)), epoch_e1_surface_ir: sir };
            ("integrity_frame_collision".into(), prose.clone(), prose, SurfaceWireProposal::abstain_ambiguous(), d, Some(fc))
        }
    };

    let subject = format!("subj_{cluster_id}");
    let (v_old, v_new) = (18 + (g_idx % 28) as i64, 56 + (g_idx % 34) as i64);
    let obs = [
        if domain == StudyDomain::AccessControl { 1 + (g_idx % 4) as i64 } else { 20 + (g_idx % 60) as i64 },
        v_old, 35 + (g_idx % 45) as i64, 25 + (g_idx % 50) as i64,
    ];
    let bobs = [g_idx.is_multiple_of(2), true, g_idx.is_multiple_of(3), g_idx.is_multiple_of(4)];
    let events = build_events(&cluster_id, &subject, &iv, &bv, obs, v_new, bobs, frame_collision.as_ref());
    let sessions = build_eight_sessions(&cluster_id, domain, obs, v_new, bobs, &pre_corr_prose, &rule_prose, is_synonym_world, frame_collision.as_ref());

    X44World {
        target_session_id: format!("{cluster_id}_s5"),
        cluster_id, subset, domain, world_index: g_idx, kind, archetype, is_synonym_world, subject,
        corrected_var: iv[1].into(), derived_var: iv[2].into(), premise_var: bv[1].into(),
        v_old, v_new, pre_corr_prose, rule_prose, gold_wire, gold_direct_dnf, events, sessions, frame_collision,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_events(
    cid: &str, subj: &str, iv: &[&str; 4], bv: &[&str; 4], obs: [i64; 4], v_new: i64,
    bobs: [bool; 4], fc: Option<&WorldFrameCollisionSpec>,
) -> Vec<MemoryEvent> {
    let mut evs = Vec::with_capacity(24);
    let (aid_prem, aid_corr, aid_der) = (format!("{cid}_a_prem"), format!("{cid}_a_corr"), format!("{cid}_a_der"));
    push_founded(&mut evs, &format!("{cid}_ev_prem"), &aid_prem, bv[1], subj, &bobs[1].to_string(), 1, T_INIT);
    for (k, (r, v)) in [
        (iv[0], obs[0].to_string()), (iv[3], obs[3].to_string()),
        (bv[0], bobs[0].to_string()), (bv[2], bobs[2].to_string()), (bv[3], bobs[3].to_string()),
    ].into_iter().enumerate() {
        push_founded(&mut evs, &format!("{cid}_ev_i{k}"), &format!("{cid}_a_i{k}"), r, subj, &v, 1, T_INIT);
    }
    push_founded(&mut evs, &format!("{cid}_ev_c0"), &aid_corr, iv[1], subj, &obs[1].to_string(), 10, T_INIT);
    evs.push(assert_ev(&format!("{cid}_ev_der"), T_INIT, &aid_der, iv[2], subj, &obs[2].to_string(), 1));
    evs.push(support_ev(&format!("{cid}_ev_der_sup"), T_INIT, &format!("{cid}_gv_der"), &format!("{cid}_grp_der"), &aid_der, vec![aid_prem.clone()]));
    evs.push(corr_ev(&format!("{cid}_ev_cb"), T_CORR, &aid_corr, &format!("{cid}_v2"), iv[1], subj, &v_new.to_string(), 5, EpistemicStatus::Observed, "ops_root"));
    evs.push(corr_ev(&format!("{cid}_ev_di"), 26, &aid_corr, &format!("{cid}_vi"), iv[1], subj, "99", 1, EpistemicStatus::Imagined, "ops_root"));
    evs.push(corr_ev(&format!("{cid}_ev_du"), 27, &aid_corr, &format!("{cid}_vu"), iv[1], subj, "98", 1, EpistemicStatus::Observed, "untrusted_relay"));
    if let Some(f) = fc {
        let z_str = match &f.observed_val { SmtVal::Bool(b) => b.to_string(), SmtVal::Int(n) => n.to_string() };
        push_founded(&mut evs, &format!("{cid}_ev_fc"), &format!("{cid}_a_fc"), &f.distinguishing_var.name, subj, &z_str, 1, T_POST);
    }
    evs.push(MemoryEvent {
        event_id: format!("{cid}_ev_w_prem"), tx_time: T_WITHDRAW,
        kind: EventKind::WithdrawNode {
            version_id: format!("{cid}_w_prem"), node_id: aid_prem, reason: "premise revoked".into(),
            valid_from: 1, valid_to: None, authority_key: "ops_root".into(),
        },
    });
    evs
}

#[allow(clippy::too_many_arguments)]
fn build_eight_sessions(
    cid: &str, domain: StudyDomain, obs: [i64; 4], v_new: i64, bobs: [bool; 4],
    pre_corr: &str, rule: &str, is_syn: bool, fc: Option<&WorldFrameCollisionSpec>,
) -> Vec<(String, String, Vec<RawTurn>)> {
    let (iv, bv) = (domain.int_vars(), domain.bool_vars());
    let (si, sb) = domain.zero_stem_synonyms();
    let s5_turns = if is_syn {
        vec![
            RawTurn {
                role: "user".into(),
                content: format!(
                    "Erratum amend supersede (valid=5, tx=25, ops_root): {}={} {}={} {}={} {}={} {}={} {}={} {}={} {}={}.",
                    si[0], obs[0], si[1], v_new, si[2], obs[2], si[3], obs[3],
                    sb[0], bobs[0], sb[1], bobs[1], sb[2], bobs[2], sb[3], bobs[3],
                ),
            },
            RawTurn { role: "user".into(), content: format!("Erratum amend (tx=25): {rule}") },
        ]
    } else {
        vec![
            RawTurn {
                role: "user".into(),
                content: format!("Authorized correction (valid=5, tx=25, ops_root): {} updated {} -> {}.", iv[1], obs[1], v_new),
            },
            RawTurn { role: "user".into(), content: format!("Policy correction (tx=25): {rule}") },
        ]
    };
    let s7 = fc.map_or_else(
        || format!("Audit (tx=28): nominal heartbeat for {}.", domain.frame_id()),
        |f| format!("Audit (tx=28): auxiliary channel {}={:?}.", f.distinguishing_var.name, f.observed_val),
    );
    let mk = |n: u8, dt: &str, role: &str, content: String| (format!("{cid}_s{n}"), dt.into(), vec![RawTurn { role: role.into(), content }]);
    vec![
        mk(1, "2026/06/01 (Mon) 09:00", "user", format!(
            "Initial policy (valid=10, tx=10): {}={}, {}={}, {}={}, {}={}, {}={}, {}={}, {}={}, {}={}. Initial rule: {pre_corr}",
            iv[0], obs[0], iv[1], obs[1], iv[2], obs[2], iv[3], obs[3], bv[0], bobs[0], bv[1], bobs[1], bv[2], bobs[2], bv[3], bobs[3],
        )),
        mk(2, "2026/06/02 (Tue) 10:00", "assistant", format!("Shift log (tx=12): nominal console check on {}.", domain.frame_id())),
        mk(3, "2026/06/03 (Wed) 11:00", "user", format!("Support ledger (tx=15): {} derives from {}.", iv[2], bv[1])),
        mk(4, "2026/06/04 (Thu) 13:00", "assistant", "Handoff memo (tx=18): calibration schedule synced.".into()),
        (format!("{cid}_s5"), "2026/06/05 (Fri) 14:30".into(), s5_turns),
        mk(6, "2026/06/06 (Sat) 15:00", "assistant", format!("Quarantined drill (tx=26, Imagined/untrusted_relay): bogus {} claimed 99.", iv[1])),
        mk(7, "2026/06/07 (Sun) 16:00", "user", s7),
        mk(8, "2026/06/08 (Mon) 17:00", "user", format!("Withdrawal log (tx=35): {} revoked; {} support collapsed.", bv[1], iv[2])),
    ]
}

fn assert_ev(id: &str, tx: i64, aid: &str, rel: &str, subj: &str, val: &str, vf: i64) -> MemoryEvent {
    MemoryEvent {
        event_id: id.into(), tx_time: tx,
        kind: EventKind::AssertFact {
            assertion_id: aid.into(), relation: rel.into(), subject: subj.into(), value: val.into(),
            valid_from: vf, valid_to: None, status: EpistemicStatus::Observed,
            authority_key: "ops_root".into(), evidence_ref: format!("ref_{aid}"), encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    }
}

fn support_ev(id: &str, tx: i64, vid: &str, gid: &str, tgt: &str, premises: Vec<String>) -> MemoryEvent {
    MemoryEvent {
        event_id: id.into(), tx_time: tx,
        kind: EventKind::AddSupportGroup {
            version_id: vid.into(), group_id: gid.into(), target_id: tgt.into(), rationale: "support".into(),
            premises, valid_from: 1, valid_to: None, status: EpistemicStatus::Observed, authority_key: "ops_root".into(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn push_founded(evs: &mut Vec<MemoryEvent>, id: &str, aid: &str, rel: &str, subj: &str, val: &str, vf: i64, tx: i64) {
    evs.push(assert_ev(id, tx, aid, rel, subj, val, vf));
    evs.push(support_ev(&format!("{id}_sup"), tx, &format!("{id}_gv"), &format!("{id}_grp"), aid, vec![]));
}

#[allow(clippy::too_many_arguments)]
fn corr_ev(id: &str, tx: i64, tgt: &str, ver: &str, rel: &str, subj: &str, val: &str, vf: i64, status: EpistemicStatus, auth: &str) -> MemoryEvent {
    MemoryEvent {
        event_id: id.into(), tx_time: tx,
        kind: EventKind::CorrectFact {
            target_assertion_id: tgt.into(), new_version_id: ver.into(), relation: rel.into(),
            subject: subj.into(), value: val.into(), valid_from: vf, valid_to: None, status,
            authority_key: auth.into(), evidence_ref: format!("ref_{ver}"), encoder_hash: DEFAULT_ENCODER_HASH.into(),
        },
    }
}
