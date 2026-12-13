//! Strata 3 & 4: equivalent rewrites and enrolled contradiction negative controls.

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::{BenchmarkCluster, Rng, SplitCtx, Stratum, spec_digest};

pub(super) fn push_rewrite_and_contra(ctx: &SplitCtx<'_>, rng: &mut Rng, idx: &mut usize, clusters: &mut Vec<BenchmarkCluster>) {
    let split = ctx.split;
    let is_confirm = ctx.is_confirm;
    let domains = ctx.domains;
    let risk_vals = ctx.risk_vals;
    let load_vals = ctx.load_vals;
    let quota_vals = ctx.quota_vals;
    let role_vals = ctx.role_vals;
    // -------------------------------------------------------------------------
    // Stratum 3: equivalent_rewrite (12 clusters)
    // -------------------------------------------------------------------------
    for i in 0..12 {
        *idx += 1;
        let cid = format!("{}-{:02}", split.as_str(), *idx);
        let dom = (*rng.pick(domains)).to_string();
        let r = risk_vals[(i + i / 6) % risk_vals.len()];
        let l = load_vals[(i + 1 + i / 5) % load_vals.len()];
        let q = quota_vals[(i + 2 + i / 8) % quota_vals.len()];
        let role = role_vals[(i + i / 7) % role_vals.len()];

        let (prose, gold) = match i % 6 {
            0 => (
                if !is_confirm {
                    format!(
                        "Block no request unless either risk_score strictly exceeds {r} or load_pct is at least {l}."
                    )
                } else {
                    format!(
                        "Never refuse an action except when risk_score is greater than {r} or load_pct reaches {l} or higher."
                    )
                },
                // !(risk > r || load >= l)  <=>  risk <= r && load < l
                CirProposal::ground(
                    vec![],
                    vec![vec![
                        CirAtom::new(VarName::RiskScore, CmpOp::Le, r),
                        CirAtom::new(VarName::LoadPct, CmpOp::Lt, l),
                    ]],
                ),
            ),
            1 => (
                if !is_confirm {
                    format!(
                        "Deny access whenever neither mfa is enabled nor role_level is at least {role}; allow otherwise."
                    )
                } else {
                    format!(
                        "Reject the caller only when neither mfa holds nor role_level reaches {role} or above; admit otherwise."
                    )
                },
                // !(!mfa && !(role >= role))  <=>  mfa || role >= role
                CirProposal::ground(
                    vec![],
                    vec![
                        vec![CirAtom::bool_is(VarName::Mfa, true)],
                        vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)],
                    ],
                ),
            ),
            2 => (
                if !is_confirm {
                    format!(
                        "Unless emergency is true, reject every request whose quota_used is {q} or higher; allow all others."
                    )
                } else {
                    format!(
                        "Except during active emergency override, block any transaction with quota_used at least {q}; permit the rest."
                    )
                },
                // emergency == 0 => quota < q  <=>  emergency == 1 || quota < q
                CirProposal::ground(
                    vec![CirAtom::bool_is(VarName::Emergency, false)],
                    vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]],
                ),
            ),
            3 => (
                if !is_confirm {
                    format!(
                        "It is forbidden for a verified caller to run without risk_score strictly below {r}; unverified callers are unconstrained."
                    )
                } else {
                    format!(
                        "No verified participant may proceed unless risk_score stays under {r}; this rule does not restrict unverified participants."
                    )
                },
                CirProposal::ground(
                    vec![CirAtom::bool_is(VarName::Verified, true)],
                    vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)]],
                ),
            ),
            4 => (
                if !is_confirm {
                    format!(
                        "Ensure that it is not the case that both load_pct is above {l} and sandboxed is false."
                    )
                } else {
                    format!(
                        "Disallow the combination where load_pct strictly exceeds {l} while sandboxed is disabled; allow all other states."
                    )
                },
                // !(load > l && !sandboxed)  <=>  load <= l || sandboxed == 1
                CirProposal::ground(
                    vec![],
                    vec![
                        vec![CirAtom::new(VarName::LoadPct, CmpOp::Le, l)],
                        vec![CirAtom::bool_is(VarName::Sandboxed, true)],
                    ],
                ),
            ),
            _ => (
                if !is_confirm {
                    format!(
                        "Permit the call whenever {r} is at least risk_score and {role} does not exceed role_level."
                    )
                } else {
                    format!(
                        "Admit the call provided {r} is greater than or equal to risk_score and {role} is at most role_level."
                    )
                },
                CirProposal::ground(
                    vec![],
                    vec![vec![
                        CirAtom::new(VarName::RiskScore, CmpOp::Le, r),
                        CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role),
                    ]],
                ),
            ),
        };

        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid,
            split,
            stratum: Stratum::EquivalentRewrite,
            domain_context: dom,
            source_prose: prose,
            spec_frame_digest: digest,
            gold,
            ambiguity_pair: None,
        });
    }

    // -------------------------------------------------------------------------
    // Stratum 4: contradiction_negative (10 clusters — enrolled negative controls!)
    // -------------------------------------------------------------------------
    for i in 0..10 {
        *idx += 1;
        let cid = format!("{}-{:02}", split.as_str(), *idx);
        let dom = (*rng.pick(domains)).to_string();
        let r_lo = risk_vals[i % 3]; // e.g. 18, 24, 30
        let r_hi = risk_vals[5 + (i % 3)]; // e.g. 48, 54, 62 (> r_lo)
        let l_lo = load_vals[i % 2]; // e.g. 55, 64
        let l_hi = load_vals[4 + (i % 2)]; // e.g. 84, 88 (> l_lo)

        let prose = match i % 5 {
            0 => {
                if !is_confirm {
                    format!(
                        "When load_pct strictly exceeds {l_hi} and load_pct is at most {l_lo}, grant expedited access if mfa is enabled."
                    )
                } else {
                    format!(
                        "Under the premise that load_pct is greater than {l_hi} while load_pct does not exceed {l_lo}, allow passage when mfa is active."
                    )
                }
            }
            1 => {
                if !is_confirm {
                    format!(
                        "Only when mfa is enabled and mfa is disabled simultaneously, require risk_score at most {r_hi}."
                    )
                } else {
                    format!(
                        "Whenever verified is true and verified is false at the same time, enforce risk_score below {r_hi}."
                    )
                }
            }
            2 => {
                if !is_confirm {
                    format!(
                        "For verified callers, require risk_score strictly below {r_lo} and risk_score at least {r_hi}."
                    )
                } else {
                    format!(
                        "When sandboxed is false, demand that risk_score remain under {r_lo} while risk_score is {r_hi} or above."
                    )
                }
            }
            3 => {
                let hi_r = if i < 5 { 4 } else { 5 };
                let lo_r = if i < 5 { 2 } else { 1 };
                if !is_confirm {
                    format!(
                        "Allow execution only if role_level is at least {hi_r} and role_level is strictly below {lo_r}."
                    )
                } else {
                    format!(
                        "Grant clearance whenever role_level strictly exceeds {hi_r} and role_level is at most {lo_r}."
                    )
                }
            }
            _ => {
                let q_lo = quota_vals[i % 2];
                let q_hi = quota_vals[3 + (i % 2)];
                if !is_confirm {
                    if i < 5 {
                        format!(
                            "When emergency is active and emergency is disabled, permit requests with quota_used at most {q_lo}."
                        )
                    } else {
                        format!(
                            "When sandboxed is enabled and sandboxed is disabled, permit requests with quota_used at most {q_hi}."
                        )
                    }
                } else {
                    format!(
                        "Provided quota_used exceeds {q_hi} and quota_used is at most {q_lo}, require mfa enabled."
                    )
                }
            }
        };

        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid,
            split,
            stratum: Stratum::ContradictionNegative,
            domain_context: dom,
            source_prose: prose,
            spec_frame_digest: digest,
            gold: CirProposal::abstain_contradiction(),
            ambiguity_pair: None,
        });
    }

}
