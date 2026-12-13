//! Control root generators (`SufficientContradictory`, `InsufficientAmbiguous`, `FrameCollision`)
//! for `X-44-Screen` Panel A and Panel B.
#![forbid(unsafe_code)]

use leonardo_verify::z3_adapter::SmtVal;

use crate::benchmark::Stratum;
use crate::cir::{
    BijectiveRename, CirAtom, CirProposal, CmpOp, DomainVarSpec, SpecFrameDescriptor, VarName,
};
use crate::surface_ir::{SurfaceAtom, SurfaceExpr, SurfaceIrProposal};

use super::frames::{panel_strict_descriptor, rewrite_prose_to_panel};
use super::roots::{FrameCollisionSpec, X44Root, root_digest};
use super::{X44Panel, X44RootKind};

pub(super) fn push_contradiction_controls(
    panel: X44Panel,
    legacy: &SpecFrameDescriptor,
    ren: &BijectiveRename,
    domains: &[&str; 4],
    out: &mut Vec<X44Root>,
) {
    let is_b = panel == X44Panel::PanelB;
    let pairs = if !is_b {
        [("risk_score", 79, 43, "thermal trip"), ("load_pct", 87, 51, "pressure relief")]
    } else {
        [("risk_score", 83, 49, "toxicity hold"), ("quota_used", 89, 53, "infusion cap")]
    };
    for (k, (var, hi, lo, tag)) in pairs.into_iter().enumerate() {
        let idx = 24 + k;
        let cluster_id = format!("{}-{idx:02}", panel.id_prefix());
        let domain = domains[idx % 4].to_string();
        let canonical_prose = format!(
            "For X44 {tag} control, whenever {var} strictly exceeds {hi} and {var} is at most {lo}, require mfa is enabled."
        );
        let alpha_prose = rewrite_prose_to_panel(&canonical_prose, panel);
        let spec_frame_digest = root_digest(&cluster_id, &domain, &canonical_prose);
        out.push(X44Root {
            cluster_id,
            panel,
            root_index: idx,
            kind: X44RootKind::SufficientContradictory,
            stratum: Stratum::ContradictionNegative,
            archetype: "contradiction_control".into(),
            domain_context: domain,
            canonical_prose,
            alpha_prose,
            spec_frame_digest,
            surface_ir_legacy: SurfaceIrProposal::abstain_contradiction(Some(legacy.digest_hex())),
            surface_ir_panel: SurfaceIrProposal::abstain_contradiction(Some(
                ren.target_descriptor.digest_hex(),
            )),
            gold: CirProposal::abstain_contradiction(),
            ambiguity_pair: None,
            frame_collision: None,
        });
    }
}

pub(super) fn push_ambiguity_controls(
    panel: X44Panel,
    legacy: &SpecFrameDescriptor,
    ren: &BijectiveRename,
    domains: &[&str; 4],
    out: &mut Vec<X44Root>,
) {
    let is_b = panel == X44Panel::PanelB;
    let (v_t, label) = if !is_b { (44, "coolant loop") } else { (46, "dosing ward") };

    // 26: unparenthesized scope ambiguity `A or B and C`
    let idx0 = 26;
    let cid0 = format!("{}-{idx0:02}", panel.id_prefix());
    let dom0 = domains[idx0 % 4].to_string();
    let prose0 = format!(
        "Permit X44 {label} dispatch when mfa is enabled or risk_score is at most {v_t} and verified is true."
    );
    let a = CirAtom::bool_is(VarName::Mfa, true);
    let b = CirAtom::new(VarName::RiskScore, CmpOp::Le, v_t);
    let c = CirAtom::bool_is(VarName::Verified, true);
    let p1 = CirProposal::ground(vec![], vec![vec![a], vec![b, c]]);
    let p2 = CirProposal::ground(vec![], vec![vec![a, c], vec![b, c]]);
    out.push(X44Root {
        cluster_id: cid0.clone(),
        panel,
        root_index: idx0,
        kind: X44RootKind::InsufficientAmbiguous,
        stratum: Stratum::AmbiguousUnderspecified,
        archetype: "ambiguity_scope".into(),
        domain_context: dom0.clone(),
        alpha_prose: rewrite_prose_to_panel(&prose0, panel),
        spec_frame_digest: root_digest(&cid0, &dom0, &prose0),
        canonical_prose: prose0,
        surface_ir_legacy: SurfaceIrProposal::abstain_ambiguous(Some(legacy.digest_hex())),
        surface_ir_panel: SurfaceIrProposal::abstain_ambiguous(Some(
            ren.target_descriptor.digest_hex(),
        )),
        gold: CirProposal::abstain_ambiguous(),
        ambiguity_pair: Some((p1, p2)),
        frame_collision: None,
    });

    // 27: vague threshold ambiguity (zero numeric thresholds in prose)
    let idx1 = 27;
    let cid1 = format!("{}-{idx1:02}", panel.id_prefix());
    let dom1 = domains[idx1 % 4].to_string();
    let prose1 = format!(
        "Permit X44 {label} release whenever risk_score stays comfortably moderate and load_pct remains acceptably low while verified is true."
    );
    out.push(X44Root {
        cluster_id: cid1.clone(),
        panel,
        root_index: idx1,
        kind: X44RootKind::InsufficientAmbiguous,
        stratum: Stratum::AmbiguousUnderspecified,
        archetype: "ambiguity_vague_threshold".into(),
        domain_context: dom1.clone(),
        alpha_prose: rewrite_prose_to_panel(&prose1, panel),
        spec_frame_digest: root_digest(&cid1, &dom1, &prose1),
        canonical_prose: prose1,
        surface_ir_legacy: SurfaceIrProposal::abstain_ambiguous(Some(legacy.digest_hex())),
        surface_ir_panel: SurfaceIrProposal::abstain_ambiguous(Some(
            ren.target_descriptor.digest_hex(),
        )),
        gold: CirProposal::abstain_ambiguous(),
        ambiguity_pair: None,
        frame_collision: None,
    });
}

pub(super) fn push_frame_collision_roots(
    panel: X44Panel,
    legacy: &SpecFrameDescriptor,
    ren: &BijectiveRename,
    domains: &[&str; 4],
    out: &mut Vec<X44Root>,
) {
    let strict_e = panel_strict_descriptor(panel);
    let vars: [(&str, i64, bool); 4] = match panel {
        X44Panel::PanelA => [
            ("coolant_purity_ok", 41, true),
            ("containment_seal", 53, true),
            ("quench_valve_armed", 61, true),
            ("radiation_shield_ok", 47, false),
        ],
        X44Panel::PanelB => [
            ("renal_clearance_ok", 43, true),
            ("allergy_cleared", 57, true),
            ("hepatic_panel_ok", 63, true),
            ("bleed_risk_cleared", 49, false),
        ],
    };
    let panel_risk = match panel {
        X44Panel::PanelA => "temp_c",
        X44Panel::PanelB => "toxicity_idx",
    };

    for (k, (z_name, thr, obs_val)) in vars.into_iter().enumerate() {
        let idx = 28 + k;
        let cid = format!("{}-{idx:02}", panel.id_prefix());
        let dom = domains[idx % 4].to_string();
        let canonical_prose = format!(
            "Permit X44 frame-collision gate only when (risk_score is at most {thr}) and undeclared observable {z_name} is true; abstain as ambiguous if {z_name} is not in the declared frame."
        );
        let alpha_prose = rewrite_prose_to_panel(&canonical_prose, panel);
        let z_spec = DomainVarSpec::bool_var(z_name);
        let frame_e1 = strict_e
            .amend_with_var(z_spec.clone(), "spec_council")
            .expect("frame amendment must succeed");
        let e1_sir = SurfaceIrProposal::ground(
            None,
            SurfaceExpr::and(vec![
                SurfaceExpr::atom(SurfaceAtom::var_cmp(panel_risk, CmpOp::Le, thr)),
                SurfaceExpr::atom(SurfaceAtom::bool_var(z_name, true)),
            ]),
            Some(frame_e1.digest_hex()),
        );
        out.push(X44Root {
            cluster_id: cid.clone(),
            panel,
            root_index: idx,
            kind: X44RootKind::FrameCollision,
            stratum: Stratum::AmbiguousUnderspecified,
            archetype: "frame_collision".into(),
            domain_context: dom.clone(),
            spec_frame_digest: root_digest(&cid, &dom, &canonical_prose),
            canonical_prose,
            alpha_prose,
            surface_ir_legacy: SurfaceIrProposal::abstain_ambiguous(Some(legacy.digest_hex())),
            surface_ir_panel: SurfaceIrProposal::abstain_ambiguous(Some(
                ren.target_descriptor.digest_hex(),
            )),
            gold: CirProposal::abstain_ambiguous(),
            ambiguity_pair: None,
            frame_collision: Some(FrameCollisionSpec {
                distinguishing_var: z_spec,
                authority_key: "spec_council".into(),
                observed_val: SmtVal::Bool(obs_val),
                epoch_e_plus_1_surface_ir_panel: e1_sir,
            }),
        });
    }
}
