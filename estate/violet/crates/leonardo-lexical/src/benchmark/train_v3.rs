//! Study X-43 `Split::Train` v3 (`N = 1,536`): 512 replay clusters + 1,024 compositional
//! propositional & interval algebra clusters with fresh independent phrasing.

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::train_v2_ctrl::generate_train_v2;
use super::{BenchmarkCluster, Rng, Split, Stratum, spec_digest};

#[derive(Clone)]
struct AtomPhrase {
    atom: CirAtom,
    pos: String,
    neg: String,
}

impl AtomPhrase {
    fn not(&self) -> CirAtom {
        self.atom.negate()
    }
}

const V3_DOMAINS: &[&str] = &[
    "Zero-Trust Gateway",
    "Ledger Signing Guard",
    "Compute Quota Broker",
    "Artifact Promotion Gate",
    "Runtime Sandbox Policy",
    "Cluster Egress Control",
    "Key Escrow Rule",
    "Telemetry Ingest Gate",
    "Canary Traffic Policy",
    "Snapshot Restore Guard",
    "Storage Tier Router",
    "Worker Lease Policy",
];

const V3_BOOLS: [VarName; 4] = [VarName::Mfa, VarName::Verified, VarName::Emergency, VarName::Sandboxed];
const V3_INTS: [VarName; 4] = [VarName::RiskScore, VarName::LoadPct, VarName::QuotaUsed, VarName::RoleLevel];

fn make_bool_phrase(var: VarName, val: bool, style: usize) -> AtomPhrase {
    let n = var.as_str();
    let (pos, neg) = match (val, style % 3) {
        (true, 0) => (format!("{n} is active"), format!("{n} is inactive")),
        (true, 1) => (format!("{n} is enabled"), format!("{n} is disabled")),
        (true, _) => (format!("{n} is on"), format!("{n} is off")),
        (false, 0) => (format!("{n} is inactive"), format!("{n} is active")),
        (false, 1) => (format!("{n} is disabled"), format!("{n} is enabled")),
        (false, _) => (format!("{n} is off"), format!("{n} is on")),
    };
    AtomPhrase { atom: CirAtom::bool_is(var, val), pos, neg }
}

fn make_int_phrase(var: VarName, op: CmpOp, val: i64, style: usize) -> AtomPhrase {
    let n = var.as_str();
    let (pos, neg) = match (op, style % 2) {
        (CmpOp::Lt, 0) => (format!("{n} < {val}"), format!("{n} >= {val}")),
        (CmpOp::Lt, _) => (format!("{n} is under {val}"), format!("{n} is at least {val}")),
        (CmpOp::Le, 0) => (format!("{n} <= {val}"), format!("{n} > {val}")),
        (CmpOp::Le, _) => (format!("{n} does not exceed {val}"), format!("{n} exceeds {val}")),
        (CmpOp::Gt, 0) => (format!("{n} > {val}"), format!("{n} <= {val}")),
        (CmpOp::Gt, _) => (format!("{n} is above {val}"), format!("{n} is at most {val}")),
        (CmpOp::Ge, 0) => (format!("{n} >= {val}"), format!("{n} < {val}")),
        (CmpOp::Ge, _) => (format!("{n} reaches at least {val}"), format!("{n} stays below {val}")),
        (CmpOp::Eq, _) => (format!("{n} equals {val}"), format!("{n} differs from {val}")),
        (CmpOp::Ne, _) => (format!("{n} differs from {val}"), format!("{n} equals {val}")),
    };
    AtomPhrase { atom: CirAtom::new(var, op, val), pos, neg }
}

fn pick_int_val(var: VarName, rng: &mut Rng) -> i64 {
    match var {
        VarName::RoleLevel => *rng.pick(&[1, 2, 3, 4]),
        VarName::RiskScore => *rng.pick(&[12, 16, 20, 26, 32, 38, 44, 52, 57, 63, 69, 74, 82, 88]),
        VarName::LoadPct => *rng.pick(&[14, 21, 28, 34, 42, 49, 56, 62, 68, 75, 81, 87, 92]),
        VarName::QuotaUsed => *rng.pick(&[13, 19, 27, 33, 40, 48, 54, 61, 67, 76, 83, 91]),
        _ => 1,
    }
}

fn pick_distinct_props(rng: &mut Rng, count: usize, style: usize) -> Vec<AtomPhrase> {
    let mut vars: Vec<VarName> = Vec::new();
    vars.extend_from_slice(&V3_BOOLS);
    vars.extend_from_slice(&V3_INTS);
    for i in (1..vars.len()).rev() {
        let j = (rng.next_u64() as usize) % (i + 1);
        vars.swap(i, j);
    }
    let ops = [CmpOp::Lt, CmpOp::Le, CmpOp::Gt, CmpOp::Ge];
    vars.into_iter()
        .take(count)
        .enumerate()
        .map(|(k, v)| {
            if v.is_bool() {
                make_bool_phrase(v, ((rng.next_u64() as usize) + k).is_multiple_of(2), style + k)
            } else {
                let op = *rng.pick(&ops);
                let val = pick_int_val(v, rng);
                make_int_phrase(v, op, val, style + k)
            }
        })
        .collect()
}

fn synthesize_v3_rewrite(family: usize, rng: &mut Rng, style: usize) -> (String, CirProposal) {
    let props = pick_distinct_props(rng, 5, style);
    let (a, b, c, d, g) = (&props[0], &props[1], &props[2], &props[3], &props[4]);
    let iv = *rng.pick(&[VarName::RiskScore, VarName::LoadPct, VarName::QuotaUsed]);
    let iv_s = iv.as_str();
    let lo = *rng.pick(&[12, 18, 25, 31, 37, 43]);
    let hi = lo + *rng.pick(&[15, 22, 29, 36, 41]);
    let pk_cands: Vec<VarName> = [VarName::RoleLevel, VarName::RiskScore, VarName::LoadPct, VarName::QuotaUsed]
        .into_iter()
        .filter(|&v| v != a.atom.var)
        .collect();
    let pk_var = *rng.pick(&pk_cands);
    let pk_val = if pk_var == VarName::RoleLevel { *rng.pick(&[1, 2, 3, 4]) } else { *rng.pick(&[16, 28, 44, 62, 77]) };
    let verb_allow = *rng.pick(&["Approve", "Grant", "Accept", "Pass", "Admit"]);
    let verb_deny = *rng.pick(&["Refuse", "Bar", "Halt", "Drop", "Disallow"]);

    match family % 16 {
        0 => (
            format!("In any case where {}, {} must also hold; leave other cases unrestricted.", b.neg, a.neg),
            CirProposal::ground(vec![a.atom], vec![vec![b.atom]]),
        ),
        1 => (
            format!("{verb_deny} a request if ({}), ({}), and ({}) all occur together; {verb_allow} all remaining cases.", a.pos, b.pos, c.pos),
            CirProposal::ground(vec![], vec![vec![a.not()], vec![b.not()], vec![c.not()]]),
        ),
        2 => (
            format!("{verb_allow} strictly when none of ({}), ({}), or ({}) is true.", a.pos, b.pos, c.pos),
            CirProposal::ground(vec![], vec![vec![a.not(), b.not(), c.not()]]),
        ),
        3 => (
            format!("For every call where ({}) applies, at least one of ({}) or ({}) is mandatory; other calls are unconstrained.", g.pos, a.pos, b.pos),
            CirProposal::ground(vec![g.atom], vec![vec![a.atom], vec![b.atom]]),
        ),
        4 => (
            format!("{verb_allow} solely when ({}) and ({}) disagree (one holds and the other fails).", a.pos, b.pos),
            CirProposal::ground(vec![], vec![vec![a.atom, b.not()], vec![a.not(), b.atom]]),
        ),
        5 => (
            format!("{verb_allow} precisely when ({}) and ({}) agree (both true or both false).", a.pos, b.pos),
            CirProposal::ground(vec![], vec![vec![a.atom, b.atom], vec![a.not(), b.not()]]),
        ),
        6 => (
            format!("Under condition ({}), forbid both ({}) and ({}) individually (neither may hold); ignore other traffic.", g.pos, a.pos, b.pos),
            CirProposal::ground(vec![g.atom], vec![vec![a.not(), b.not()]]),
        ),
        7 => (
            format!("When ({}) holds, ({}) and ({}) must not coincide; all other states pass.", g.pos, a.pos, b.pos),
            CirProposal::ground(vec![g.atom], vec![vec![a.not()], vec![b.not()]]),
        ),
        8 => (
            format!("{verb_allow} only if Gate-A ({} or {}) and Gate-B ({} or {}) are both satisfied.", a.pos, b.pos, c.pos, d.pos),
            CirProposal::ground(vec![], vec![vec![a.atom, c.atom], vec![a.atom, d.atom], vec![b.atom, c.atom], vec![b.atom, d.atom]]),
        ),
        9 => (
            format!("{verb_deny} traffic whose {iv_s} lies within the closed band [{lo}, {hi}]; {verb_allow} values outside it."),
            CirProposal::ground(vec![], vec![vec![CirAtom::new(iv, CmpOp::Lt, lo)], vec![CirAtom::new(iv, CmpOp::Gt, hi)]]),
        ),
        10 => (
            format!("{verb_deny} traffic with {lo} < {iv_s} < {hi}; {verb_allow} boundary values and all states outside that open span."),
            CirProposal::ground(vec![], vec![vec![CirAtom::new(iv, CmpOp::Le, lo)], vec![CirAtom::new(iv, CmpOp::Ge, hi)]]),
        ),
        11 => (
            format!("If either ({}) or ({}) is true, require ({}); if both are false, allow unconditionally.", a.pos, b.pos, c.pos),
            CirProposal::ground(vec![], vec![vec![a.not(), b.not()], vec![c.atom]]),
        ),
        12 => (
            format!("Inside scope ({}), whenever ({}) holds, enforce ({}); otherwise no restriction applies.", g.pos, a.pos, b.pos),
            CirProposal::ground(vec![g.atom, a.atom], vec![vec![b.atom]]),
        ),
        13 => (
            format!("{verb_deny} if ({}) holds, or if both ({}) and ({}) hold at once; {verb_allow} everything else.", c.pos, a.pos, b.pos),
            CirProposal::ground(vec![], vec![vec![a.not(), c.not()], vec![b.not(), c.not()]]),
        ),
        14 => (
            format!("{verb_deny} states where {} equals {pk_val} while ({}) holds; {verb_allow} all remaining states.", pk_var.as_str(), a.pos),
            CirProposal::ground(vec![], vec![vec![CirAtom::new(pk_var, CmpOp::Ne, pk_val)], vec![a.not()]]),
        ),
        _ => (
            format!("{verb_allow} if ({}) holds, or else if ({}) and ({}) both hold.", g.pos, a.pos, b.pos),
            CirProposal::ground(vec![], vec![vec![g.atom], vec![a.atom, b.atom]]),
        ),
    }
}

pub fn generate_train_v3() -> Vec<BenchmarkCluster> {
    let mut rng = Rng::new(0x5843_91C4_70B2_A319);
    let mut clusters = Vec::with_capacity(1536);
    let mut id_num = 4000usize;

    // 1. Stratified 512-cluster replay from X-39 Split::Train v2 (preserving all legacy skills).
    let v2 = generate_train_v2();
    let targets = [
        (Stratum::BoundaryStrictInclusive, 128usize),
        (Stratum::ConditionalPrecondition, 128usize),
        (Stratum::EquivalentRewrite, 96usize),
        (Stratum::ContradictionNegative, 80usize),
        (Stratum::AmbiguousUnderspecified, 80usize),
    ];
    for (st, want) in targets {
        let mut pool: Vec<BenchmarkCluster> = v2.iter().filter(|c| c.stratum == st).cloned().collect();
        for i in (1..pool.len()).rev() {
            let j = (rng.next_u64() as usize) % (i + 1);
            pool.swap(i, j);
        }
        for mut item in pool.into_iter().take(want) {
            item.cluster_id = format!("train-{id_num}");
            id_num += 1;
            clusters.push(item);
        }
    }

    // 2. 896 fresh compositional propositional & interval rewrite clusters (16 families x 56).
    for i in 0..896usize {
        let family = i % 16;
        let dom = format!("{} #{}", *rng.pick(V3_DOMAINS), i + 1);
        let (prose, gold) = synthesize_v3_rewrite(family, &mut rng, i / 16);
        let cid = format!("train-{id_num}");
        id_num += 1;
        let spec_frame_digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::EquivalentRewrite,
            domain_context: dom, source_prose: prose, gold, ambiguity_pair: None, spec_frame_digest,
        });
    }

    // 3. 64 compositional contradictions.
    for i in 0..64usize {
        let dom = format!("{} C-{}", *rng.pick(V3_DOMAINS), i + 1);
        let iv = *rng.pick(&[VarName::RiskScore, VarName::LoadPct, VarName::QuotaUsed]);
        let lo = *rng.pick(&[22, 31, 41, 52]);
        let hi = lo + *rng.pick(&[14, 19, 25]);
        let b = *rng.pick(&V3_BOOLS);
        let prose = match i % 3 {
            0 => format!("Admit calls only when {} > {hi} and simultaneously {} <= {lo}.", iv.as_str(), iv.as_str()),
            1 => format!("Require both {} is active and {} is inactive at the exact same instant to proceed.", b.as_str(), b.as_str()),
            _ => format!("Inside scope ({} >= {hi} and {} < {lo}), enforce {} is active.", iv.as_str(), iv.as_str(), b.as_str()),
        };
        let cid = format!("train-{id_num}");
        id_num += 1;
        let spec_frame_digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::ContradictionNegative,
            domain_context: dom, source_prose: prose, gold: CirProposal::abstain_contradiction(),
            ambiguity_pair: None, spec_frame_digest,
        });
    }

    // 4. 64 compositional ambiguities (unparenthesized precedence & missing numeric thresholds).
    for i in 0..64usize {
        let dom = format!("{} A-{}", *rng.pick(V3_DOMAINS), i + 1);
        let props = pick_distinct_props(&mut rng, 3, i);
        let (a, b, c) = (&props[0], &props[1], &props[2]);
        let (prose, amb_pair) = if i % 2 == 0 {
            let p1 = CirProposal::ground(vec![], vec![vec![a.atom], vec![b.atom, c.atom]]);
            let p2 = CirProposal::ground(vec![], vec![vec![a.atom, c.atom], vec![b.atom, c.atom]]);
            (format!("Approve requests when {} or {} and {} without extra grouping.", a.pos, b.pos, c.pos), Some((p1, p2)))
        } else {
            let iv = *rng.pick(&[VarName::RiskScore, VarName::LoadPct, VarName::QuotaUsed]);
            (format!("Allow execution only if {} stays reasonably moderate and {} is healthy.", iv.as_str(), a.pos), None)
        };
        let cid = format!("train-{id_num}");
        id_num += 1;
        let spec_frame_digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::AmbiguousUnderspecified,
            domain_context: dom, source_prose: prose, gold: CirProposal::abstain_ambiguous(),
            ambiguity_pair: amb_pair, spec_frame_digest,
        });
    }

    assert_eq!(clusters.len(), 1536);
    clusters
}
