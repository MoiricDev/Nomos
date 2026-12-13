//! Fresh Study X-41 `dev` rewrite roots (`19` independent structural archetypes) + `12` fresh controls.

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::x41_controls::{BOOLS, Prop, X41CtrlConfig, push_x41_controls, rev_text};
use super::{BenchmarkCluster, Rng, Split, Stratum, spec_digest};

pub(super) struct RewriteArchetypeInput {
    pub p1: Prop,
    pub p2: Prop,
    pub p3: Prop,
    pub p4: Prop,
    pub g1: Prop,
    pub g2: Prop,
    pub int_v1: VarName,
    pub lo1: i64,
    pub hi1: i64,
    pub int_v2: VarName,
    pub rev_a: CirAtom,
    pub rev_b: CirAtom,
    pub punct_var: VarName,
    pub punct_val: i64,
}

pub(super) fn synthesize_archetype(
    kind: usize,
    inp: &RewriteArchetypeInput,
    style: usize,
) -> (String, CirProposal) {
    let (a, b, c, d, g1, g2) = (&inp.p1, &inp.p2, &inp.p3, &inp.p4, &inp.g1, &inp.g2);
    let iv1 = inp.int_v1.as_str();
    let iv2 = inp.int_v2.as_str();
    match kind {
        0 => (
            format!("Whenever {}, require {}; all other calls are unrestricted.", b.neg, a.neg),
            CirProposal::ground(vec![a.atom], vec![vec![b.atom]]),
        ),
        1 => (
            format!("Block execution when all three conditions hold simultaneously: ({}, {}, and {}); permit all other states.", a.pos, b.pos, c.pos),
            CirProposal::ground(vec![], vec![vec![a.not()], vec![b.not()], vec![c.not()]]),
        ),
        2 => (
            format!("No caller satisfying ({}) may proceed unless either ({}) or ({}) holds; all remaining callers face no restriction.", a.pos, b.pos, c.pos),
            CirProposal::ground(vec![a.atom], vec![vec![b.atom], vec![c.atom]]),
        ),
        3 => (
            format!("Authorize access if and only if exactly one of ({}) or ({}) is satisfied (reject when both hold, and reject when neither holds).", a.pos, b.pos),
            CirProposal::ground(vec![], vec![vec![a.atom, b.not()], vec![a.not(), b.atom]]),
        ),
        4 => (
            format!("Permit the call if and only if ({}) and ({}) match (either both hold together, or neither holds).", a.pos, b.pos),
            CirProposal::ground(vec![], vec![vec![a.atom, b.atom], vec![a.not(), b.not()]]),
        ),
        5 => (
            format!("Whenever ({}) holds, prohibit both ({}) and ({}) (allow only if neither holds); all other requests are permitted.", g1.pos, a.pos, b.pos),
            CirProposal::ground(vec![g1.atom], vec![vec![a.not(), b.not()]]),
        ),
        6 => (
            format!("Given ({}), never permit ({}) together with ({}) at once; allow any other state.", g1.pos, a.pos, b.pos),
            CirProposal::ground(vec![g1.atom], vec![vec![a.not()], vec![b.not()]]),
        ),
        7 => (
            format!("Admit if and only if Stage 1 holds (either {} or {}) and Stage 2 holds (either {} or {}).", a.pos, b.pos, c.pos, d.pos),
            CirProposal::ground(vec![], vec![vec![a.atom, c.atom], vec![a.atom, d.atom], vec![b.atom, c.atom], vec![b.atom, d.atom]]),
        ),
        8 => (
            format!("Reject every request where {iv1} is at least {} while {iv1} is at most {}; allow all remaining requests.", inp.lo1, inp.hi1),
            CirProposal::ground(vec![], vec![vec![CirAtom::new(inp.int_v1, CmpOp::Lt, inp.lo1)], vec![CirAtom::new(inp.int_v1, CmpOp::Gt, inp.hi1)]]),
        ),
        9 => (
            format!("Deny whenever {iv1} strictly exceeds {} and {iv1} is strictly below {}; allow every state outside that open interval.", inp.lo1, inp.hi1),
            CirProposal::ground(vec![], vec![vec![CirAtom::new(inp.int_v1, CmpOp::Le, inp.lo1)], vec![CirAtom::new(inp.int_v1, CmpOp::Ge, inp.hi1)]]),
        ),
        10 => (
            format!("Whenever either ({}) or ({}) holds, enforce ({}); if neither holds, permit unconditionally.", g1.pos, g2.pos, a.pos),
            CirProposal::ground(vec![], vec![vec![g1.not(), g2.not()], vec![a.atom]]),
        ),
        11 => (
            format!("For workloads with ({}), enforce that whenever ({}) holds, ({}) must hold; all other cases are allowed.", g1.pos, g2.pos, a.pos),
            CirProposal::ground(vec![g1.atom, g2.atom], vec![vec![a.atom]]),
        ),
        12 => (
            format!("Forbid both ({}), and the joint pair ({} together with {}); allow every other combination.", c.pos, a.pos, b.pos),
            CirProposal::ground(vec![], vec![vec![a.not(), c.not()], vec![b.not(), c.not()]]),
        ),
        13 => (
            format!("Reject requests unless either ({}) holds, or both ({}) and ({}) hold simultaneously; allow otherwise.", g1.pos, a.pos, b.pos),
            CirProposal::ground(vec![], vec![vec![g1.atom], vec![a.atom, b.atom]]),
        ),
        14 => (
            format!("Block execution if either ({}) or ({}); authorize every remaining request.", rev_text(inp.rev_a), rev_text(inp.rev_b)),
            CirProposal::ground(vec![], vec![vec![inp.rev_a.negate(), inp.rev_b.negate()]]),
        ),
        15 => {
            let pvar = inp.punct_var.as_str();
            let pv = inp.punct_val;
            let verb = if style.is_multiple_of(2) { "Prohibit" } else { "Refuse" };
            (
                format!("{verb} both ({pvar} equals {pv}), and ({}); permit all other cases.", a.neg),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(inp.punct_var, CmpOp::Ne, pv), a.atom]]),
            )
        }
        16 => (
            format!("Provided ({}), mandate ({}) unless exempt because ({}); non-matching requests are permitted.", g1.pos, a.pos, g2.pos),
            CirProposal::ground(vec![g1.atom, g2.not()], vec![vec![a.atom]]),
        ),
        17 => (
            format!("Refuse any call where both {iv1} is at most {} and {iv2} is at least {}; allow all remaining calls.", inp.lo1, inp.hi1),
            CirProposal::ground(vec![], vec![vec![CirAtom::new(inp.int_v1, CmpOp::Gt, inp.lo1)], vec![CirAtom::new(inp.int_v2, CmpOp::Lt, inp.hi1)]]),
        ),
        18 => (
            format!("Under ({}), permit if and only if ({}) and ({}) match (either both hold, or neither holds); allow all remaining callers.", g1.pos, a.pos, b.pos),
            CirProposal::ground(vec![g1.atom], vec![vec![a.atom, b.atom], vec![a.not(), b.not()]]),
        ),
        19 => (
            format!("Provided ({}), forbid every one of ({}, {}, and {}); calls outside that guard pass unconditionally.", g1.pos, a.pos, b.pos, c.pos),
            CirProposal::ground(vec![g1.atom], vec![vec![a.not(), b.not(), c.not()]]),
        ),
        20 => (
            format!("Under both ({}) and ({}), never admit ({} and {}) simultaneously; permit all remaining states.", g1.pos, g2.pos, a.pos, b.pos),
            CirProposal::ground(vec![g1.atom, g2.atom], vec![vec![a.not()], vec![b.not()]]),
        ),
        21 => (
            format!("Block whenever {iv1} is at least {} while strictly below {}; allow all other inputs.", inp.lo1, inp.hi1),
            CirProposal::ground(vec![], vec![vec![CirAtom::new(inp.int_v1, CmpOp::Lt, inp.lo1)], vec![CirAtom::new(inp.int_v1, CmpOp::Ge, inp.hi1)]]),
        ),
        22 => (
            format!("Provided ({}), enforce Stage 1 (either {} or {}) together with Stage 2 ({}); allow all remaining cases.", g1.pos, a.pos, b.pos, c.pos),
            CirProposal::ground(vec![g1.atom], vec![vec![a.atom, c.atom], vec![b.atom, c.atom]]),
        ),
        _ => {
            let pvar = inp.punct_var.as_str();
            let pv = inp.punct_val;
            (
                format!("Whenever ({}) holds, forbid combining ({pvar} equals {pv}) with ({}); allow all other requests.", g1.pos, a.neg),
                CirProposal::ground(vec![g1.atom], vec![vec![CirAtom::new(inp.punct_var, CmpOp::Ne, pv)], vec![a.atom]]),
            )
        }
    }
}

pub fn generate_x41_dev() -> Vec<BenchmarkCluster> {
    let domains: &[&str] = &[
        "Microgrid Dispatch Guard",
        "Satellite Link Arbiter",
        "Firmware Rollback Policy",
        "Treasury Settlement Gate",
        "Cryo Chamber Interlock",
        "Rail Signal Interlock",
        "Cleanroom Airlock Control",
        "Subsea Valve Policy",
    ];
    let risk_v = [12, 16, 20, 26, 29, 35, 41, 52];
    let load_v = [24, 32, 38, 44, 53, 62, 70, 81];
    let quota_v = [19, 27, 33, 42, 49, 57, 68, 79];
    let mut rng = Rng::new(0x5841_0001_0000_D3E7);
    let mut clusters = Vec::with_capacity(31);

    for arch in 0..19 {
        let cid = format!("x41-dev-rew-{:02}", arch + 1);
        let dom = domains[arch % domains.len()].to_string();
        let rv = risk_v[arch % risk_v.len()];
        let lv = load_v[(arch * 3 + 1) % load_v.len()];
        let qv = quota_v[(arch * 5 + 2) % quota_v.len()];
        let rol = ((arch % 4) + 1) as i64;
        let b1 = BOOLS[arch % 4];
        let b2 = BOOLS[(arch + 1) % 4];
        let b3 = BOOLS[(arch + 2) % 4];

        let inp = RewriteArchetypeInput {
            p1: Prop::from_atom(CirAtom::new(VarName::RiskScore, CmpOp::Lt, rv), arch),
            p2: Prop::from_atom(CirAtom::new(VarName::LoadPct, CmpOp::Le, lv), arch + 1),
            p3: Prop::from_atom(CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, qv), arch + 2),
            p4: Prop::from_atom(CirAtom::bool_is(b1, arch % 2 == 0), arch),
            g1: Prop::from_atom(CirAtom::bool_is(b2, true), arch),
            g2: Prop::from_atom(CirAtom::bool_is(b3, false), arch + 1),
            int_v1: if arch % 2 == 0 { VarName::RiskScore } else { VarName::LoadPct },
            lo1: if arch % 2 == 0 { 16 } else { 32 },
            hi1: if arch % 2 == 0 { 52 } else { 70 },
            int_v2: VarName::QuotaUsed,
            rev_a: CirAtom::new(VarName::RiskScore, CmpOp::Gt, rv),
            rev_b: CirAtom::new(VarName::QuotaUsed, CmpOp::Le, qv),
            punct_var: VarName::RoleLevel,
            punct_val: rol,
        };
        let (prose, gold) = synthesize_archetype(arch, &inp, arch);
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid,
            split: Split::X41Dev,
            stratum: Stratum::EquivalentRewrite,
            domain_context: dom,
            source_prose: prose,
            spec_frame_digest: digest,
            gold,
            ambiguity_pair: None,
        });
    }

    push_x41_controls(
        &X41CtrlConfig {
            split: Split::X41Dev,
            prefix: "x41-dev",
            domains,
            vague_adj: &["modest", "conservative", "minimal", "tolerable", "bounded", "gentle"],
            risk_pairs: &[(16, 41), (20, 52)],
            load_pairs: &[(24, 62), (38, 81)],
            quota_pairs: &[(19, 57), (33, 79)],
            role_bounds: &[(1, 3), (2, 4)],
            n_contra: 6,
            n_ambig: 6,
        },
        &mut rng,
        &mut clusters,
    );
    assert_eq!(clusters.len(), 31);
    clusters
}
