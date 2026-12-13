//! Deterministic generator for the `2 x 32 = 64` disjoint public `Train` diagnostic roots
//! (`x44-scr-a-00..31` for Panel A thermal interlocks; `x44-scr-b-00..31` for Panel B clinical dosing).
#![forbid(unsafe_code)]

use leonardo_core::{
    ContentDigest,
    canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher},
};
use leonardo_verify::z3_adapter::SmtVal;
use serde::{Deserialize, Serialize};

use crate::benchmark::{BenchmarkCluster, PublicPromptCase, Split, Stratum};
use crate::cir::{CirProposal, CmpOp, DomainVarSpec, SpecFrameDescriptor};
use crate::surface_ir::{LowerOutcome, SurfaceAtom, SurfaceExpr, SurfaceIrProposal, lower_to_core_cir};

use super::frames::{legacy_to_panel_bijection, panel_strict_descriptor, rewrite_prose_to_panel};
use super::roots_controls::{
    push_ambiguity_controls, push_contradiction_controls, push_frame_collision_roots,
};
use super::{X44Panel, X44RootKind};

/// Epoch `e -> e+1` frame-collision contract for the 4 `FrameCollision` roots per panel.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrameCollisionSpec {
    pub distinguishing_var: DomainVarSpec,
    pub authority_key: String,
    pub observed_val: SmtVal,
    pub epoch_e_plus_1_surface_ir_panel: SurfaceIrProposal,
}

/// Complete pre-adjudicated `X-44-Screen` diagnostic root.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X44Root {
    pub cluster_id: String,
    pub panel: X44Panel,
    pub root_index: usize,
    pub kind: X44RootKind,
    pub stratum: Stratum,
    pub archetype: String,
    pub domain_context: String,
    pub canonical_prose: String,
    pub alpha_prose: String,
    pub spec_frame_digest: String,
    pub surface_ir_legacy: SurfaceIrProposal,
    pub surface_ir_panel: SurfaceIrProposal,
    pub gold: CirProposal,
    pub ambiguity_pair: Option<(CirProposal, CirProposal)>,
    pub frame_collision: Option<FrameCollisionSpec>,
}

impl X44Root {
    pub fn to_canonical_public(&self) -> PublicPromptCase {
        PublicPromptCase {
            cluster_id: self.cluster_id.clone(),
            split: Split::Train,
            domain_context: self.domain_context.clone(),
            source_prose: self.canonical_prose.clone(),
            spec_frame_digest: self.spec_frame_digest.clone(),
        }
    }

    pub fn to_alpha_public(&self) -> PublicPromptCase {
        PublicPromptCase {
            cluster_id: self.cluster_id.clone(),
            split: Split::Train,
            domain_context: self.domain_context.clone(),
            source_prose: self.alpha_prose.clone(),
            spec_frame_digest: panel_strict_descriptor(self.panel).digest_hex(),
        }
    }

    pub fn to_benchmark_cluster(&self) -> BenchmarkCluster {
        BenchmarkCluster {
            cluster_id: self.cluster_id.clone(),
            split: Split::Train,
            stratum: self.stratum,
            domain_context: self.domain_context.clone(),
            source_prose: self.canonical_prose.clone(),
            spec_frame_digest: self.spec_frame_digest.clone(),
            gold: self.gold.clone(),
            ambiguity_pair: self.ambiguity_pair.clone(),
        }
    }
}

pub(super) fn root_digest(cluster_id: &str, domain: &str, prose: &str) -> String {
    let mut h = CanonicalHasher::new("leonardo.x44_screen.root", CANONICAL_ENCODING_VERSION);
    h.update_str(cluster_id);
    h.update_str(domain);
    h.update_str(prose);
    let d: ContentDigest = h.finish();
    d.to_string()
}

/// Generate all `64` disjoint public `Train` diagnostic roots (`32` Panel A + `32` Panel B).
pub fn generate_x44_screen_roots() -> Vec<X44Root> {
    let mut out = Vec::with_capacity(64);
    for panel in X44Panel::ALL {
        generate_panel_roots(panel, &mut out);
    }
    assert_eq!(out.len(), 64);
    out
}

fn panel_domains(panel: X44Panel) -> [&'static str; 4] {
    match panel {
        X44Panel::PanelA => [
            "X44 Thermal Loop Interlock",
            "X44 Steam Header Relief Guard",
            "X44 Heat Exchanger Bypass Gate",
            "X44 Containment Trip Interlock",
        ],
        X44Panel::PanelB => [
            "X44 Oncology Infusion Dosing",
            "X44 ICU Nephrotoxic Triage",
            "X44 Vasopressor Escalation Guard",
            "X44 Anticoagulant Dual-Check",
        ],
    }
}

fn generate_panel_roots(panel: X44Panel, out: &mut Vec<X44Root>) {
    let legacy = SpecFrameDescriptor::legacy_access_v1();
    let ren = legacy_to_panel_bijection(panel);
    let domains = panel_domains(panel);

    for idx in 0..24usize {
        let cluster_id = format!("{}-{idx:02}", panel.id_prefix());
        let domain = domains[idx % 4].to_string();
        let (archetype, canonical_prose, surface_ir_legacy) =
            build_rewrite_root(panel, idx, &legacy);
        let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&surface_ir_legacy, &legacy) else {
            panic!("X-44-Screen root {cluster_id} failed SurfaceIR -> CoreCIR lowering");
        };
        let gold = lowered
            .legacy_cir
            .expect("legacy_access_v1 must yield legacy CirProposal");
        let surface_ir_panel = surface_ir_legacy
            .rename_bijectively(&ren)
            .expect("bijective rename of SurfaceIR must succeed");
        let alpha_prose = rewrite_prose_to_panel(&canonical_prose, panel);
        let spec_frame_digest = root_digest(&cluster_id, &domain, &canonical_prose);
        out.push(X44Root {
            cluster_id,
            panel,
            root_index: idx,
            kind: X44RootKind::SufficientUnique,
            stratum: Stratum::EquivalentRewrite,
            archetype: archetype.to_string(),
            domain_context: domain,
            canonical_prose,
            alpha_prose,
            spec_frame_digest,
            surface_ir_legacy,
            surface_ir_panel,
            gold,
            ambiguity_pair: None,
            frame_collision: None,
        });
    }

    push_contradiction_controls(panel, &legacy, &ren, &domains, out);
    push_ambiguity_controls(panel, &legacy, &ren, &domains, out);
    push_frame_collision_roots(panel, &legacy, &ren, &domains, out);
}

fn build_rewrite_root(
    panel: X44Panel,
    idx: usize,
    legacy: &SpecFrameDescriptor,
) -> (&'static str, String, SurfaceIrProposal) {
    use SurfaceExpr as E;
    let d = Some(legacy.digest_hex());
    let vc = |v, op, n| E::atom(SurfaceAtom::var_cmp(v, op, n));
    let cc = |n, op, v| E::atom(SurfaceAtom::const_cmp(n, op, v));
    let bv = |v, b| E::atom(SurfaceAtom::bool_var(v, b));
    let bc = |b, v| E::atom(SurfaceAtom::bool_const_lhs(b, CmpOp::Eq, v));

    let is_b = panel == X44Panel::PanelB;
    let rep = idx / 12;
    let arch = idx % 12;
    let t_risk = if !is_b { 34 + (idx as i64) * 2 } else { 37 + (idx as i64) * 2 };
    let t_load = if !is_b { 47 + (idx as i64) * 2 } else { 50 + (idx as i64) * 2 };
    let t_quota = if !is_b { 31 + (idx as i64) * 2 } else { 36 + (idx as i64) * 2 };
    let t_tier = if rep == 0 { 2 } else { 1 };
    let act = if !is_b { "interlock release" } else { "dosing protocol" };

    match arch {
        0 => (
            "xor_uncond",
            if rep == 0 {
                format!("Authorize {act} if and only if strictly one of (risk_score is at most {t_risk}) or (emergency is active) holds; block if both hold or if neither holds.")
            } else {
                format!("Clear {act} exclusively when exactly one of (mfa is enabled) or (sandboxed is active) holds (forbid both together and forbid neither).")
            },
            if rep == 0 {
                SurfaceIrProposal::ground(None, E::xor(vc("risk_score", CmpOp::Le, t_risk), bv("emergency", true)), d)
            } else {
                SurfaceIrProposal::ground(None, E::xor(bv("mfa", true), bv("sandboxed", true)), d)
            },
        ),
        1 => (
            "xor_guarded",
            if rep == 0 {
                format!("Whenever (verified is true), authorize {act} if and only if exactly one of (role_level is at least {t_tier}) or (emergency is active) holds; outside that guard, permit unconditionally.")
            } else {
                format!("Whenever (load_pct is below {t_load}), clear {act} if and only if strictly one of (mfa is enabled) or (quota_used is at most {t_quota}) holds; all other cases pass.")
            },
            if rep == 0 {
                SurfaceIrProposal::ground(Some(bv("verified", true)), E::xor(vc("role_level", CmpOp::Ge, t_tier), bv("emergency", true)), d)
            } else {
                SurfaceIrProposal::ground(Some(vc("load_pct", CmpOp::Lt, t_load)), E::xor(bv("mfa", true), vc("quota_used", CmpOp::Le, t_quota)), d)
            },
        ),
        2 => (
            "demorgan_or_and",
            if rep == 0 {
                format!("For {act}, prohibit any state where either (emergency is active), or both (risk_score strictly exceeds {t_risk}) and (verified is false) hold; allow every other state.")
            } else {
                format!("In {act}, block whenever either (sandboxed is active), or both (load_pct is at least {t_load}) and (mfa is disabled) hold; permit all remaining states.")
            },
            if rep == 0 {
                SurfaceIrProposal::ground(None, E::not(E::or(vec![bv("emergency", true), E::and(vec![vc("risk_score", CmpOp::Gt, t_risk), E::not(bv("verified", true))])])), d)
            } else {
                SurfaceIrProposal::ground(None, E::not(E::or(vec![bv("sandboxed", true), E::and(vec![vc("load_pct", CmpOp::Ge, t_load), E::not(bv("mfa", true))])])), d)
            },
        ),
        3 => (
            "demorgan_and3",
            if rep == 0 {
                format!("Reject {act} when all three conditions hold at once: (risk_score exceeds {t_risk}, load_pct is at least {t_load}, and sandboxed is active); permit all other combinations.")
            } else {
                format!("Halt {act} whenever all three hold simultaneously: (quota_used exceeds {t_quota}, mfa is disabled, and emergency is active); allow every remaining state.")
            },
            if rep == 0 {
                SurfaceIrProposal::ground(None, E::not(E::and(vec![vc("risk_score", CmpOp::Gt, t_risk), vc("load_pct", CmpOp::Ge, t_load), bv("sandboxed", true)])), d)
            } else {
                SurfaceIrProposal::ground(None, E::not(E::and(vec![vc("quota_used", CmpOp::Gt, t_quota), bv("mfa", false), bv("emergency", true)])), d)
            },
        ),
        4 => (
            "demorgan_guarded_nor",
            format!("Given (verified is true), forbid both (risk_score strictly exceeds {t_risk}) and (load_pct is at least {t_load}) individually (allow only when neither holds); all other {act} calls pass."),
            SurfaceIrProposal::ground(Some(bv("verified", true)), E::not(E::or(vec![vc("risk_score", CmpOp::Gt, t_risk), vc("load_pct", CmpOp::Ge, t_load)])), d),
        ),
        5 => (
            "demorgan_guarded_nand",
            format!("Under (role_level is at least {t_tier}), never permit (quota_used exceeds {t_quota}) together with (sandboxed is active) at the same time; all other {act} states are permitted."),
            SurfaceIrProposal::ground(Some(vc("role_level", CmpOp::Ge, t_tier)), E::not(E::and(vec![vc("quota_used", CmpOp::Gt, t_quota), bv("sandboxed", true)])), d),
        ),
        6 => (
            "reversed_const_cmp",
            format!("Whenever (threshold {t_tier} is at most role_level), enforce for {act} that (ceiling {t_risk} strictly exceeds risk_score), (limit {t_load} is at least load_pct), and (true equals mfa); permit outside that guard."),
            SurfaceIrProposal::ground(Some(cc(t_tier, CmpOp::Le, "role_level")), E::and(vec![cc(t_risk, CmpOp::Gt, "risk_score"), cc(t_load, CmpOp::Ge, "load_pct"), bc(true, "mfa")]), d),
        ),
        7 => (
            "reversed_const_demorgan",
            format!("For {act}, block whenever both (threshold {t_quota} is strictly below quota_used) and (cutoff {t_risk} does not exceed risk_score) hold simultaneously; allow every other state."),
            SurfaceIrProposal::ground(None, E::not(E::and(vec![cc(t_quota, CmpOp::Lt, "quota_used"), cc(t_risk, CmpOp::Le, "risk_score")])), d),
        ),
        8 => (
            "unless_exempt_weak",
            if rep == 0 {
                format!("Whenever (verified is true), mandate (mfa is enabled) for {act} unless exempt because (emergency is active) (when exempt, allow regardless); non-matching states are unrestricted.")
            } else {
                format!("Whenever (load_pct is below {t_load}), mandate (risk_score is at most {t_risk}) for {act} unless exempt because (sandboxed is active) (when exempt, permit unconditionally); all other states pass.")
            },
            if rep == 0 {
                SurfaceIrProposal::ground(Some(bv("verified", true)), E::unless(bv("mfa", true), bv("emergency", true), false), d)
            } else {
                SurfaceIrProposal::ground(Some(vc("load_pct", CmpOp::Lt, t_load)), E::unless(vc("risk_score", CmpOp::Le, t_risk), bv("sandboxed", true), false), d)
            },
        ),
        9 => (
            "unless_biconditional",
            format!("Permit {act} if and only if (risk_score is at most {t_risk}) unless (sandboxed is active) (strict biconditional unless: allow when strictly one of those two holds)."),
            SurfaceIrProposal::ground(None, E::unless(vc("risk_score", CmpOp::Le, t_risk), bv("sandboxed", true), true), d),
        ),
        10 => (
            "double_negation",
            format!("Whenever it is not the case that (verified is false), never fail to enforce for {act} that both (role_level is at least {t_tier}) and (not (sandboxed is active)) hold; allow otherwise."),
            SurfaceIrProposal::ground(Some(E::not(E::not(bv("verified", true)))), E::not(E::not(E::and(vec![vc("role_level", CmpOp::Ge, t_tier), E::not(bv("sandboxed", true))]))), d),
        ),
        _ => (
            "nested_guard_implies",
            format!("Under normal {act} when neither (emergency is active) nor (sandboxed is active) holds, enforce that whenever (role_level is at least {t_tier}) then both (risk_score is at most {t_risk}) and (mfa is enabled); allow all other states."),
            SurfaceIrProposal::ground(Some(E::not(E::or(vec![bv("emergency", true), bv("sandboxed", true)]))), E::implies(vc("role_level", CmpOp::Ge, t_tier), E::and(vec![vc("risk_score", CmpOp::Le, t_risk), bv("mfa", true)])), d),
        ),
    }
}
