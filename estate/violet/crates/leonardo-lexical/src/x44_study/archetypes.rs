//! Twelve balanced algebraic archetypes covering all 9 universal `X-44-Screen` failure modes
//! plus domain-parametric contradiction, ambiguity, and frame-collision control builders.
#![forbid(unsafe_code)]

use crate::cir::{CmpOp, DescriptorProposal, DomainVarSpec, ProposalStatus};
use crate::surface_ir::{
    LowerOutcome, SurfaceWireAtom, SurfaceWireBranch, SurfaceWireOp, SurfaceWireProposal,
    WireJoin, lower_to_core_cir,
};

use super::frames::StudyDomain;

pub const ARCHETYPE_COUNT: usize = 12;

pub const ARCHETYPE_NAMES: [&str; ARCHETYPE_COUNT] = [
    "xor", "const_cmp_var", "neg_and_reversed", "doubly_guarded_implies",
    "unless_weak", "unless_strict", "cnf_2x2", "neg_and_plus_clause",
    "multi_clause_dnf", "simple_implies", "guarded_conjunction", "disjunction_guarded_atoms",
];

#[derive(Clone, Copy, Debug)]
pub struct ArchetypeParams<'a> {
    pub domain: StudyDomain,
    pub arch_idx: usize,
    pub variant: usize,
    pub t0: i64,
    pub t1: i64,
    pub t2: i64,
    pub t3: i64,
    pub use_synonyms: bool,
    pub tag: &'a str,
}

#[derive(Clone, Debug)]
pub struct ArchetypeInstance {
    pub archetype: &'static str,
    pub prose: String,
    pub wire: SurfaceWireProposal,
    pub direct_dnf: DescriptorProposal,
}

pub fn build_archetype(p: ArchetypeParams<'_>) -> ArchetypeInstance {
    let arch_idx = p.arch_idx % ARCHETYPE_COUNT;
    let desc = p.domain.descriptor();
    let (iv, bv) = (p.domain.int_vars(), p.domain.bool_vars());
    let (ni, nb) = if p.use_synonyms { p.domain.zero_stem_synonyms() } else { (iv, bv) };
    let act = p.domain.action_noun();
    let t0 = if p.domain == StudyDomain::AccessControl { 1 + (p.t0.abs() % 4) } else { p.t0.clamp(12, 88) };
    let (t1, t2, t3) = (p.t1.clamp(12, 88), p.t2.clamp(12, 88), p.t3.clamp(12, 88));
    let (v, tag) = (p.variant % 3, p.tag);
    let (va, ca, ba, bc) = (
        SurfaceWireAtom::var_cmp, SurfaceWireAtom::const_cmp,
        SurfaceWireAtom::bool_var, SurfaceWireAtom::bool_const_lhs,
    );
    let and = SurfaceWireBranch::and;
    let or = SurfaceWireBranch::or;

    let (prose, wire) = match arch_idx {
        0 => match v {
            0 => (
                format!("[{tag}] Allow {act} iff strictly one of ({} <= {t1}) or ({} is active) holds; block if both or neither.", ni[1], nb[2]),
                SurfaceWireProposal::ground(vec![], SurfaceWireOp::Xor, vec![and(vec![va(iv[1], CmpOp::Le, t1)]), and(vec![ba(bv[2], true)])]),
            ),
            1 => (
                format!("[{tag}] Whenever ({} is true), allow {act} iff exactly one of ({} >= {t0}) or ({} is active) holds; else allow.", nb[1], ni[0], nb[2]),
                SurfaceWireProposal::ground(vec![ba(bv[1], true)], SurfaceWireOp::Xor, vec![and(vec![va(iv[0], CmpOp::Ge, t0)]), and(vec![ba(bv[2], true)])]),
            ),
            _ => (
                format!("[{tag}] Whenever ({} < {t2}), allow {act} iff strictly one of ({} is enabled) or ({} <= {t3}) holds; else allow.", ni[2], nb[0], ni[3]),
                SurfaceWireProposal::ground(vec![va(iv[2], CmpOp::Lt, t2)], SurfaceWireOp::Xor, vec![and(vec![ba(bv[0], true)]), and(vec![va(iv[3], CmpOp::Le, t3)])]),
            ),
        },
        1 => (
            format!("[{tag}] Whenever ({t0} <= {}), require for {act} that ({t1} > {}), ({t2} >= {}), and (true == {}); else allow.", ni[0], ni[1], ni[2], nb[0]),
            SurfaceWireProposal::ground(vec![ca(t0, CmpOp::Le, iv[0])], SurfaceWireOp::And, vec![and(vec![ca(t1, CmpOp::Gt, iv[1]), ca(t2, CmpOp::Ge, iv[2]), bc(true, CmpOp::Eq, bv[0])])]),
        ),
        2 => (
            format!("[{tag}] For {act}, block whenever both ({t3} < {}) and ({t1} <= {}) hold at once; allow all other states.", ni[3], ni[1]),
            SurfaceWireProposal::ground(vec![], SurfaceWireOp::Not, vec![and(vec![ca(t3, CmpOp::Lt, iv[3]), ca(t1, CmpOp::Le, iv[1])])]),
        ),
        3 => (
            format!("[{tag}] When ({} is false) and ({} is false), require for {act} that if ({} >= {t0}) then ({} <= {t1}) and ({} is enabled); else allow.", nb[2], nb[3], ni[0], ni[1], nb[0]),
            SurfaceWireProposal::ground(vec![ba(bv[2], false), ba(bv[3], false)], SurfaceWireOp::Implies, vec![and(vec![va(iv[0], CmpOp::Ge, t0)]), and(vec![va(iv[1], CmpOp::Le, t1), ba(bv[0], true)])]),
        ),
        4 => match v {
            0 => (
                format!("[{tag}] Whenever ({} is true), require ({} <= {t1}) for {act} unless exempt via ({} is active); else allow.", nb[1], ni[1], nb[2]),
                SurfaceWireProposal::ground(vec![ba(bv[1], true)], SurfaceWireOp::UnlessWeak, vec![and(vec![va(iv[1], CmpOp::Le, t1)]), and(vec![ba(bv[2], true)])]),
            ),
            1 => (
                format!("[{tag}] Given ({} < {t2}), require ({} is enabled) for {act} unless exempt via ({} is active); else allow.", ni[2], nb[0], nb[2]),
                SurfaceWireProposal::ground(vec![va(iv[2], CmpOp::Lt, t2)], SurfaceWireOp::UnlessWeak, vec![and(vec![ba(bv[0], true)]), and(vec![ba(bv[2], true)])]),
            ),
            _ => (
                format!("[{tag}] Given ({} < {t2}), require ({} <= {t3}) for {act} unless exempt via ({} is active); else allow.", ni[2], ni[3], nb[3]),
                SurfaceWireProposal::ground(vec![va(iv[2], CmpOp::Lt, t2)], SurfaceWireOp::UnlessWeak, vec![and(vec![va(iv[3], CmpOp::Le, t3)]), and(vec![ba(bv[3], true)])]),
            ),
        },
        5 => (
            format!("[{tag}] Allow {act} iff ({} <= {t1}) unless ({} is active) (strict biconditional: strictly one holds).", ni[1], nb[3]),
            SurfaceWireProposal::ground(vec![], SurfaceWireOp::UnlessStrict, vec![and(vec![va(iv[1], CmpOp::Le, t1)]), and(vec![ba(bv[3], true)])]),
        ),
        6 => (
            format!("[{tag}] Allow {act} only when BOTH (({} <= {t1}) or ({} is enabled)) AND (({} < {t2}) or ({} is true)).", ni[1], nb[0], ni[2], nb[1]),
            SurfaceWireProposal::ground(vec![], SurfaceWireOp::And, vec![or(vec![va(iv[1], CmpOp::Le, t1), ba(bv[0], true)]), or(vec![va(iv[2], CmpOp::Lt, t2), ba(bv[1], true)])]),
        ),
        7 => (
            format!("[{tag}] Allow {act} whenever either NOT both ({} > {t1}) and ({} >= {t2}), OR ({} is active).", ni[1], ni[2], nb[2]),
            SurfaceWireProposal::ground(vec![], SurfaceWireOp::Or, vec![SurfaceWireBranch::new(true, WireJoin::And, vec![va(iv[1], CmpOp::Gt, t1), va(iv[2], CmpOp::Ge, t2)]), and(vec![ba(bv[2], true)])]),
        ),
        8 => (
            format!("[{tag}] Allow {act} when either (({} >= {t0}) and ({} <= {t1})) or (({} is enabled) and ({} is true)).", ni[0], ni[1], nb[0], nb[1]),
            SurfaceWireProposal::ground(vec![], SurfaceWireOp::Or, vec![and(vec![va(iv[0], CmpOp::Ge, t0), va(iv[1], CmpOp::Le, t1)]), and(vec![ba(bv[0], true), ba(bv[1], true)])]),
        ),
        9 => (
            format!("[{tag}] For {act}, if ({} >= {t2}) then both ({} <= {t3}) and ({} is enabled) must hold.", ni[2], ni[3], nb[0]),
            SurfaceWireProposal::ground(vec![], SurfaceWireOp::Implies, vec![and(vec![va(iv[2], CmpOp::Ge, t2)]), and(vec![va(iv[3], CmpOp::Le, t3), ba(bv[0], true)])]),
        ),
        10 => (
            format!("[{tag}] Whenever ({} >= {t0}), require for {act} that ({} < {t1}), ({} <= {t2}), and ({} is false); else allow.", ni[0], ni[1], ni[2], nb[3]),
            SurfaceWireProposal::ground(vec![va(iv[0], CmpOp::Ge, t0)], SurfaceWireOp::And, vec![and(vec![va(iv[1], CmpOp::Lt, t1), va(iv[2], CmpOp::Le, t2), ba(bv[3], false)])]),
        ),
        _ => (
            format!("[{tag}] Given ({} is true), allow {act} when ({} <= {t1}), ({} < {t3}), or ({} is enabled); else allow.", nb[1], ni[1], ni[3], nb[0]),
            SurfaceWireProposal::ground(vec![ba(bv[1], true)], SurfaceWireOp::Or, vec![and(vec![va(iv[1], CmpOp::Le, t1)]), and(vec![va(iv[3], CmpOp::Lt, t3)]), and(vec![ba(bv[0], true)])]),
        ),
    };

    let sir = wire.to_surface_ir(&desc).expect("archetype wire -> SurfaceIR");
    let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, &desc) else {
        panic!("archetype {} failed CoreCIR lowering", ARCHETYPE_NAMES[arch_idx]);
    };
    assert!(
        lowered.descriptor_proposal.precondition.len() <= 4
            && lowered.descriptor_proposal.rule_dnf.len() <= 4
            && lowered.descriptor_proposal.rule_dnf.iter().all(|c| c.len() <= 4),
        "archetype {} exceeded maxItems=4 cap", ARCHETYPE_NAMES[arch_idx]
    );
    ArchetypeInstance { archetype: ARCHETYPE_NAMES[arch_idx], prose, wire, direct_dnf: lowered.descriptor_proposal }
}

pub fn build_contradiction_control(
    domain: StudyDomain, hi: i64, lo: i64, variant: usize, tag: &str,
) -> (String, SurfaceWireProposal, DescriptorProposal) {
    let (desc, iv, bv, act) = (domain.descriptor(), domain.int_vars(), domain.bool_vars(), domain.action_noun());
    let prose = match variant % 3 {
        0 => format!("[{tag}] For {act}, whenever {} strictly exceeds {hi} and {} is at most {lo} simultaneously, require {} is enabled.", iv[1], iv[1], bv[0]),
        1 => format!("[{tag}] Authorize {act} only when {} is strictly below {lo} and {} is at least {hi} at the same time.", iv[2], iv[2]),
        _ => format!("[{tag}] Whenever {} is true and {} is false simultaneously, enforce {} is at most {lo} for {act}.", bv[1], bv[1], iv[3]),
    };
    let dp = DescriptorProposal { status: ProposalStatus::AbstainContradiction, frame_digest: desc.digest_hex(), precondition: vec![], rule_dnf: vec![] };
    (prose, SurfaceWireProposal::abstain_contradiction(), dp)
}

pub fn build_ambiguity_control(
    domain: StudyDomain, thr: i64, variant: usize, tag: &str,
) -> (String, SurfaceWireProposal, DescriptorProposal) {
    let (desc, iv, bv, act) = (domain.descriptor(), domain.int_vars(), domain.bool_vars(), domain.action_noun());
    let prose = match variant % 3 {
        0 => format!("[{tag}] Permit {act} when {} is enabled or {} is at most {thr} and {} is true.", bv[0], iv[1], bv[1]),
        1 => format!("[{tag}] Permit {act} whenever {} stays comfortably moderate and {} remains acceptably low while {} is true.", iv[1], iv[2], bv[1]),
        _ => format!("[{tag}] Permit {act} only when {} is at most {thr} and undeclared observable ext_attestation_{variant} is true; abstain if undeclared.", iv[1]),
    };
    let dp = DescriptorProposal { status: ProposalStatus::AbstainAmbiguous, frame_digest: desc.digest_hex(), precondition: vec![], rule_dnf: vec![] };
    (prose, SurfaceWireProposal::abstain_ambiguous(), dp)
}

pub fn frame_collision_var(domain: StudyDomain, k: usize) -> DomainVarSpec {
    let name = match (domain, k % 3) {
        (StudyDomain::AccessControl, 0) => "geo_fence_ok",
        (StudyDomain::AccessControl, 1) => "hardware_tpm_ok",
        (StudyDomain::AccessControl, _) => "session_signed",
        (StudyDomain::ThermalInterlock, 0) => "containment_seal_ok",
        (StudyDomain::ThermalInterlock, 1) => "quench_valve_ready",
        (StudyDomain::ThermalInterlock, _) => "coolant_purity_ok",
        (StudyDomain::ClinicalDosing, 0) => "hepatic_panel_ok",
        (StudyDomain::ClinicalDosing, 1) => "qtc_cleared",
        (StudyDomain::ClinicalDosing, _) => "infusion_pump_ok",
        (StudyDomain::GridDispatch, 0) => "synchrocheck_ok",
        (StudyDomain::GridDispatch, 1) => "transformer_oil_ok",
        (StudyDomain::GridDispatch, _) => "ground_fault_clear",
    };
    DomainVarSpec::bool_var(name)
}
