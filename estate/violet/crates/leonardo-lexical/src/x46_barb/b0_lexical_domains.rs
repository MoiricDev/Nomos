//! Domain-generalized `B0-lexical` baseline across all 4 `StudyDomain`s
//! (`Direct-DNF`, `CompactSir`, `H46a`) for `Confirm256` and `Custodian1024` (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::time::Instant;

use crate::b0_lexical::FrozenDraft;
use crate::benchmark::PublicPromptCase;
use crate::cir::{CmpOp, DescriptorAtom, DescriptorProposal, ProposalStatus, SpecFrameDescriptor};
use crate::surface_ir::{
    CompactSirProposal, H46aProposal, SurfaceWireAtom, SurfaceWireBranch, SurfaceWireOp,
    SurfaceWireProposal,
};
use crate::x44_study::StudyDomain;
use crate::x44_study::frames::serialize_direct_dnf_wire;

use super::eval_export_types::X46EvalRepr;

pub fn detect_study_domain(domain_context: &str, user_prompt: &str) -> Option<StudyDomain> {
    let ctx = domain_context.trim();
    if let Some(d) = StudyDomain::from_frame_id(ctx) {
        return Some(d);
    }
    StudyDomain::ALL
        .into_iter()
        .find(|&d| user_prompt.contains(d.frame_id()) || ctx.contains(d.frame_id()))
}

pub fn try_run_b0_public_case(case: &PublicPromptCase) -> Option<FrozenDraft> {
    let dom = detect_study_domain(&case.domain_context, &case.source_prose)?;
    if dom == StudyDomain::AccessControl && !case.source_prose.contains("access_control_v1") {
        return None;
    }
    let repr = if case.source_prose.contains("H46a") {
        X46EvalRepr::H46a
    } else if case.source_prose.contains("CompactSir") {
        X46EvalRepr::CompactSir
    } else {
        X46EvalRepr::DirectDnf
    };
    Some(run_b0_study_case(
        dom,
        &case.cluster_id,
        &case.source_prose,
        repr,
    ))
}

fn focus_clause(prompt: &str) -> String {
    let head = prompt.split("\nFrame:").next().unwrap_or(prompt);
    for marker in [
        "Policy correction (tx=25):",
        "Erratum amend (tx=25):",
        "Rule:",
        "Initial rule:",
    ] {
        if let Some((_, tail)) = head.rsplit_once(marker) {
            return tail.trim().to_ascii_lowercase();
        }
    }
    head.trim().to_ascii_lowercase()
}

fn parse_trailing_i64(s: &str) -> Option<i64> {
    let mut digits = String::new();
    let mut saw = false;
    for ch in s.chars() {
        if ch.is_ascii_digit() || (ch == '-' && digits.is_empty() && !saw) {
            digits.push(ch);
            saw = ch.is_ascii_digit();
        } else if saw {
            break;
        } else {
            digits.clear();
        }
    }
    if saw {
        digits.parse::<i64>().ok()
    } else {
        None
    }
}

fn invert_op(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Eq => CmpOp::Ne,
        CmpOp::Ne => CmpOp::Eq,
        CmpOp::Lt => CmpOp::Ge,
        CmpOp::Le => CmpOp::Gt,
        CmpOp::Gt => CmpOp::Le,
        CmpOp::Ge => CmpOp::Lt,
    }
}

fn extract_int_atom(lp: &str, var: &str, desc: &SpecFrameDescriptor) -> Option<DescriptorAtom> {
    let mut best: Option<(usize, CmpOp, i64)> = None;
    for (idx, _) in lp.match_indices(var) {
        let after = lp[idx + var.len()..].trim_start();
        let (op, rest) = if let Some(r) = after.strip_prefix(">=") {
            (CmpOp::Ge, r)
        } else if let Some(r) = after.strip_prefix("<=") {
            (CmpOp::Le, r)
        } else if let Some(r) = after.strip_prefix("==") {
            (CmpOp::Eq, r)
        } else if let Some(r) = after.strip_prefix("!=") {
            (CmpOp::Ne, r)
        } else if let Some(r) = after.strip_prefix('>') {
            (CmpOp::Gt, r)
        } else if let Some(r) = after.strip_prefix('<') {
            (CmpOp::Lt, r)
        } else if let Some(r) = after.strip_prefix("is at least") {
            (CmpOp::Ge, r)
        } else if let Some(r) = after.strip_prefix("at least") {
            (CmpOp::Ge, r)
        } else if let Some(r) = after.strip_prefix("is at most") {
            (CmpOp::Le, r)
        } else if let Some(r) = after.strip_prefix("at most") {
            (CmpOp::Le, r)
        } else if let Some(r) = after
            .strip_prefix("is below")
            .or_else(|| after.strip_prefix("below"))
            .or_else(|| after.strip_prefix("is under"))
        {
            (CmpOp::Lt, r)
        } else if let Some(r) = after
            .strip_prefix("is above")
            .or_else(|| after.strip_prefix("above"))
            .or_else(|| after.strip_prefix("exceeds"))
        {
            (CmpOp::Gt, r)
        } else if let Some(r) = after.strip_prefix("equals") {
            (CmpOp::Eq, r)
        } else {
            continue;
        };
        if let Some(raw_v) = parse_trailing_i64(rest) {
            let (lo, hi) = desc
                .variables
                .iter()
                .find(|d| d.name == var)
                .map_or((0, 100), |d| d.bounds());
            best = Some((idx, op, raw_v.clamp(lo, hi)));
        }
    }
    best.map(|(_, op, val)| DescriptorAtom {
        var: var.to_string(),
        op,
        val,
    })
}

fn extract_bool_atom(lp: &str, var: &str) -> Option<DescriptorAtom> {
    if lp.contains(&format!("!{var}"))
        || lp.contains(&format!("not {var}"))
        || lp.contains(&format!("{var} is false"))
        || lp.contains(&format!("{var} == false"))
        || lp.contains(&format!("{var} == 0"))
    {
        return Some(DescriptorAtom {
            var: var.into(),
            op: CmpOp::Eq,
            val: 0,
        });
    }
    if lp.contains(&format!("{var} is true"))
        || lp.contains(&format!("{var} == true"))
        || lp.contains(&format!("{var} == 1"))
        || lp.contains(var)
    {
        return Some(DescriptorAtom {
            var: var.into(),
            op: CmpOp::Eq,
            val: 1,
        });
    }
    None
}

fn propose_descriptor(domain: StudyDomain, user_prompt: &str) -> DescriptorProposal {
    let desc = domain.descriptor();
    let lp = focus_clause(user_prompt);
    if lp.contains("contradict") || lp.contains("impossible") {
        return DescriptorProposal {
            status: ProposalStatus::AbstainContradiction,
            frame_digest: desc.digest_hex(),
            precondition: vec![],
            rule_dnf: vec![],
        };
    }
    if lp.contains("undeclared")
        || lp.contains("abstain as ambiguous")
        || lp.contains("ambiguous")
        || (lp.contains(" or ") && lp.contains(" and ") && !lp.contains('('))
    {
        return DescriptorProposal {
            status: ProposalStatus::AbstainAmbiguous,
            frame_digest: desc.digest_hex(),
            precondition: vec![],
            rule_dnf: vec![],
        };
    }
    let mut atoms = Vec::new();
    for iv in domain.int_vars() {
        if let Some(a) = extract_int_atom(&lp, iv, &desc) {
            atoms.push(a);
        }
    }
    for bv in domain.bool_vars() {
        if let Some(a) = extract_bool_atom(&lp, bv) {
            atoms.push(a);
        }
    }
    if lp.starts_with("deny") || lp.starts_with("reject") || lp.starts_with("block") {
        for a in &mut atoms {
            a.op = invert_op(a.op);
        }
    }
    if atoms.is_empty() {
        return DescriptorProposal {
            status: ProposalStatus::AbstainAmbiguous,
            frame_digest: desc.digest_hex(),
            precondition: vec![],
            rule_dnf: vec![],
        };
    }
    atoms.truncate(8);
    DescriptorProposal {
        status: ProposalStatus::Ground,
        frame_digest: desc.digest_hex(),
        precondition: vec![],
        rule_dnf: vec![atoms],
    }
}

fn h46a_from_descriptor_chunked(dp: &DescriptorProposal) -> H46aProposal {
    if dp.status == ProposalStatus::Ground && dp.rule_dnf.len() == 1 && dp.rule_dnf[0].len() > 4 {
        let guard = dp
            .precondition
            .iter()
            .map(|a| SurfaceWireAtom::var_cmp(&a.var, a.op, a.val))
            .collect();
        let branches = dp.rule_dnf[0]
            .chunks(4)
            .map(|chunk| {
                SurfaceWireBranch::and(
                    chunk
                        .iter()
                        .map(|a| SurfaceWireAtom::var_cmp(&a.var, a.op, a.val))
                        .collect(),
                )
            })
            .collect();
        let wire = SurfaceWireProposal::ground(guard, SurfaceWireOp::And, branches);
        H46aProposal::from_surface_wire(&wire)
    } else {
        H46aProposal::from_descriptor_proposal(dp)
    }
}

/// Execute `B0-lexical` natively across all `4` `StudyDomain`s and all `3` X-46/X-47 representations.
pub fn run_b0_study_case(
    domain: StudyDomain,
    cluster_id: &str,
    user_prompt: &str,
    repr: X46EvalRepr,
) -> FrozenDraft {
    let t0 = Instant::now();
    let dp = propose_descriptor(domain, user_prompt);
    let raw = match repr {
        X46EvalRepr::DirectDnf => serialize_direct_dnf_wire(&dp).unwrap_or_else(|_| "{}".into()),
        X46EvalRepr::CompactSir => {
            serde_json::to_string(&CompactSirProposal::from_descriptor_proposal(&dp))
                .unwrap_or_else(|_| "{}".into())
        }
        X46EvalRepr::H46a => serde_json::to_string(&h46a_from_descriptor_chunked(&dp))
            .unwrap_or_else(|_| "{}".into()),
    };
    FrozenDraft {
        cluster_id: cluster_id.to_string(),
        model_id: "b0-lexical".into(),
        decoding_mode: format!("lexical_{}", repr.as_str()),
        raw_output: raw,
        latency_ms: t0.elapsed().as_secs_f64() * 1000.0,
        prompt_tokens: None,
        completion_tokens: None,
        error: None,
        ticks: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface_ir::parse_h46a_proposal;

    #[test]
    fn h46a_six_atom_conjunction_chunks_and_rounds_to_smt2() {
        let prompt = "[TRUSTED ops_root] Rule: Allow access request when role_level >= 4, \
            risk_score <= 32, mfa is true, verified is true, emergency is false, and sandboxed is false.\n\
            Frame: access_control_v1";
        let draft = run_b0_study_case(
            StudyDomain::AccessControl,
            "b0-6atom-test",
            prompt,
            X46EvalRepr::H46a,
        );
        let parsed = parse_h46a_proposal(&draft.raw_output).expect("valid H46aProposal");
        assert_eq!(parsed.b.len(), 2);
        assert_eq!(parsed.b[0].a.len(), 4);
        assert_eq!(parsed.b[1].a.len(), 2);
        let smt = parsed
            .to_smt2_checked(&StudyDomain::AccessControl.descriptor())
            .expect("to_smt2_checked");
        assert!(
            smt.starts_with("(and "),
            "expected conjunction SMT2, got {smt}"
        );
    }
}
