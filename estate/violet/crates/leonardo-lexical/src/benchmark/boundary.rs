//! Stratum 1: strict vs inclusive boundary clusters.

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::{BenchmarkCluster, Rng, SplitCtx, Stratum, spec_digest};

pub(super) fn push_boundary(ctx: &SplitCtx<'_>, rng: &mut Rng, idx: &mut usize, clusters: &mut Vec<BenchmarkCluster>) {
    let split = ctx.split;
    let is_confirm = ctx.is_confirm;
    let domains = ctx.domains;
    let risk_vals = ctx.risk_vals;
    let load_vals = ctx.load_vals;
    let quota_vals = ctx.quota_vals;
    let role_vals = ctx.role_vals;
    // -------------------------------------------------------------------------
    // Stratum 1: boundary_strict_inclusive (16 clusters)
    // -------------------------------------------------------------------------
    for i in 0..16 {
        *idx += 1;
        let cid = format!("{}-{:02}", split.as_str(), *idx);
        let dom = (*rng.pick(domains)).to_string();
        let r = risk_vals[(i + i / 6) % risk_vals.len()];
        let l = load_vals[(i + 1 + i / 5) % load_vals.len()];
        let q = quota_vals[(i + 2 + i / 8) % quota_vals.len()];
        let role = role_vals[(i + i / 7) % role_vals.len()];

        let (prose, gold) = match i % 8 {
            0 => (
                if !is_confirm {
                    format!(
                        "Allow the request when risk_score is strictly below {r} and mfa is enabled."
                    )
                } else {
                    format!(
                        "Permit the action only if risk_score stays strictly under {r} while mfa is active."
                    )
                },
                CirProposal::ground(
                    vec![],
                    vec![vec![
                        CirAtom::new(VarName::RiskScore, CmpOp::Lt, r),
                        CirAtom::bool_is(VarName::Mfa, true),
                    ]],
                ),
            ),
            1 => (
                if !is_confirm {
                    format!(
                        "Grant execution whenever risk_score is at most {r} and load_pct does not exceed {l}."
                    )
                } else {
                    format!(
                        "Authorize the job provided risk_score is capped at {r} inclusive and load_pct is no more than {l}."
                    )
                },
                CirProposal::ground(
                    vec![],
                    vec![vec![
                        CirAtom::new(VarName::RiskScore, CmpOp::Le, r),
                        CirAtom::new(VarName::LoadPct, CmpOp::Le, l),
                    ]],
                ),
            ),
            2 => (
                if !is_confirm {
                    format!(
                        "Approve the caller if role_level strictly exceeds {role} and quota_used is strictly under {q}."
                    )
                } else {
                    format!(
                        "Accept the operation when role_level is greater than {role} and quota_used remains below {q}."
                    )
                },
                CirProposal::ground(
                    vec![],
                    vec![vec![
                        CirAtom::new(VarName::RoleLevel, CmpOp::Gt, role),
                        CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q),
                    ]],
                ),
            ),
            3 => (
                if !is_confirm {
                    format!(
                        "Allow access when role_level is at least {role} and load_pct stays strictly below {l}."
                    )
                } else {
                    format!(
                        "Clear the request provided role_level is {role} or higher and load_pct is less than {l}."
                    )
                },
                CirProposal::ground(
                    vec![],
                    vec![vec![
                        CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role),
                        CirAtom::new(VarName::LoadPct, CmpOp::Lt, l),
                    ]],
                ),
            ),
            4 => (
                if !is_confirm {
                    format!(
                        "Permit the transaction if either risk_score is no more than {r} or role_level is at least {role}."
                    )
                } else {
                    format!(
                        "Admit the entry whenever either risk_score does not exceed {r} or role_level is {role} or above."
                    )
                },
                CirProposal::ground(
                    vec![],
                    vec![
                        vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r)],
                        vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)],
                    ],
                ),
            ),
            5 => (
                if !is_confirm {
                    format!(
                        "Reject any request whose quota_used is {q} or above; allow all other requests."
                    )
                } else {
                    format!(
                        "Block every action where quota_used reaches at least {q}, and permit all remaining actions."
                    )
                },
                CirProposal::ground(
                    vec![],
                    vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]],
                ),
            ),
            6 => (
                if !is_confirm {
                    format!(
                        "Deny traffic whenever load_pct strictly exceeds {l}; otherwise allow."
                    )
                } else {
                    format!(
                        "Refuse execution if load_pct goes above {l}, and accept otherwise."
                    )
                },
                CirProposal::ground(
                    vec![],
                    vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Le, l)]],
                ),
            ),
            _ => (
                if !is_confirm {
                    format!(
                        "Allow the session if verified is true, sandboxed is false, and risk_score is at most {r}."
                    )
                } else {
                    format!(
                        "Grant passage when verified holds, sandboxed is disabled, and risk_score is no greater than {r}."
                    )
                },
                CirProposal::ground(
                    vec![],
                    vec![vec![
                        CirAtom::bool_is(VarName::Verified, true),
                        CirAtom::bool_is(VarName::Sandboxed, false),
                        CirAtom::new(VarName::RiskScore, CmpOp::Le, r),
                    ]],
                ),
            ),
        };

        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid,
            split,
            stratum: Stratum::BoundaryStrictInclusive,
            domain_context: dom,
            source_prose: prose,
            spec_frame_digest: digest,
            gold,
            ambiguity_pair: None,
        });
    }

}
