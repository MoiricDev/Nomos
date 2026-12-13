//! Per-root solver & frame-collision sanity verification helpers for `X-44-Screen`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use leonardo_core::{DiffClass, FrameVersion};
use leonardo_verify::bitemporal::engine::TwoClockStore;
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_adapter::{SmtSpec, SmtVal};
use leonardo_verify::z3_pool::Z3Session;

use crate::admission::{AdmissionMode, admit_draft_session};
use crate::b0_lexical::FrozenDraft;
use crate::cir::{
    BijectiveRename, BoolProjection, DescriptorBoolProjection, SpecFrameDescriptor, eval_domain,
};
use crate::surface_ir::{
    LowerOutcome, SurfaceIrProposal, eval_surface_ir, lower_to_core_cir, surface_proposal_to_smt2,
};
use crate::x44_bridge::{
    AsOfEvidencePacket, FrameAmendment, FrameCollisionDecision, FrameCollisionPolicy,
};

use super::bitemporal::{RootBitemporalSpec, T_HIST, T_POST};
use super::roots::X44Root;

#[allow(clippy::too_many_arguments)]
pub(super) fn verify_groundable_root(
    root: &X44Root,
    legacy: &SpecFrameDescriptor,
    strict_desc: &SpecFrameDescriptor,
    ren: &BijectiveRename,
    val_hist_panel: Option<&BTreeMap<String, SmtVal>>,
    val_post_panel: Option<&BTreeMap<String, SmtVal>>,
    z3_leg: &mut Z3Session,
    z3_panel: &mut Z3Session,
) -> Result<()> {
    let LowerOutcome::Lowered(l_leg) = lower_to_core_cir(&root.surface_ir_legacy, legacy) else {
        bail!("legacy SurfaceIR failed to lower");
    };
    let cir = l_leg.legacy_cir.as_ref().context("missing legacy_cir")?;
    if cir != &root.gold {
        bail!("lowered CIR != root.gold");
    }
    if cir.precondition.len() > 4
        || cir.rule_dnf.len() > 4
        || cir.rule_dnf.iter().any(|c| c.len() > 4)
    {
        bail!("lowered CIR exceeds cir_json_schema maxItems=4 cap");
    }

    let LowerOutcome::Lowered(l_pan) =
        lower_to_core_cir(&root.surface_ir_panel, &ren.target_descriptor)
    else {
        bail!("panel SurfaceIR failed to lower");
    };

    for val_p in [val_hist_panel, val_post_panel].into_iter().flatten() {
        let val_l = ren.unrename_valuation(val_p).map_err(|e| anyhow::anyhow!(e))?;
        let a = eval_surface_ir(&root.surface_ir_legacy, legacy, &val_l)
            .map_err(|e| anyhow::anyhow!(e))?;
        let b = cir.eval_spec(&val_l);
        let c = eval_surface_ir(&root.surface_ir_panel, &ren.target_descriptor, val_p)
            .map_err(|e| anyhow::anyhow!(e))?;
        let d = l_pan
            .descriptor_proposal
            .eval_spec(strict_desc, val_p)
            .map_err(|e| anyhow::anyhow!(e))?;
        if a != b || a != c || a != d {
            bail!("concrete valuation mismatch: sir_leg={a}, cir={b}, sir_pan={c}, desc_pan={d}");
        }
    }

    let spec_leg = SmtSpec {
        public_vars: legacy.smt_vars(),
        aux_decls: String::new(),
        domain_expr: legacy.domain_smt2(),
        old_expr: surface_proposal_to_smt2(&root.surface_ir_legacy, legacy)
            .map_err(|e| anyhow::anyhow!(e))?,
        new_expr: cir.spec_smt2(),
    };
    let (rep_leg, _, _) = z3_leg
        .verify_diff_with_models(
            FrameVersion::v1(1),
            (root.surface_ir_legacy.content_digest(), cir.content_digest()),
            &spec_leg,
            eval_domain,
            |u| eval_surface_ir(&root.surface_ir_legacy, legacy, u).unwrap_or(false),
            |u| cir.eval_spec(u),
        )
        .context("legacy Z3 diff")?;
    if rep_leg.diff_class != DiffClass::Equivalent {
        bail!("legacy Z3 lowering mismatch: {:?}", rep_leg.diff_class);
    }

    let mut panel_sir_strict = root.surface_ir_panel.clone();
    panel_sir_strict.frame_digest = Some(strict_desc.digest_hex());
    let spec_pan = SmtSpec {
        public_vars: strict_desc.smt_vars(),
        aux_decls: String::new(),
        domain_expr: strict_desc.domain_smt2(),
        old_expr: surface_proposal_to_smt2(&panel_sir_strict, strict_desc)
            .map_err(|e| anyhow::anyhow!(e))?,
        new_expr: l_pan
            .descriptor_proposal
            .spec_smt2(strict_desc)
            .map_err(|e| anyhow::anyhow!(e))?,
    };
    let (rep_pan, _, _) = z3_panel
        .verify_diff_with_models(
            FrameVersion::v1(1),
            (panel_sir_strict.content_digest(), cir.content_digest()),
            &spec_pan,
            |u| strict_desc.eval_domain(u),
            |u| eval_surface_ir(&panel_sir_strict, strict_desc, u).unwrap_or(false),
            |u| l_pan.descriptor_proposal.eval_spec(strict_desc, u).unwrap_or(false),
        )
        .context("panel Z3 diff")?;
    if rep_pan.diff_class != DiffClass::Equivalent {
        bail!("panel Z3 lowering mismatch: {:?}", rep_pan.diff_class);
    }

    let proj = BoolProjection::compile(cir, cir);
    let vrep = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1),
        cir.content_digest(),
        cir.content_digest(),
        &proj.d_circuit,
        &proj.o_circuit,
        &proj.n_circuit,
        None,
    )?;
    if !vrep.non_vacuous || vrep.diff_class != DiffClass::Equivalent {
        bail!("Varisat non-vacuity failed on gold");
    }

    let gold_draft = FrozenDraft {
        cluster_id: root.cluster_id.clone(),
        model_id: "sanity-gold".into(),
        decoding_mode: "constrained".into(),
        raw_output: serde_json::to_string(cir)?,
        latency_ms: 1.0,
        prompt_tokens: None,
        completion_tokens: None,
        error: None,
        ticks: None,
    };
    let adm = admit_draft_session(
        &root.to_canonical_public(),
        &gold_draft,
        AdmissionMode::Witness,
        z3_leg,
    );
    if !adm.admitted {
        bail!("Witness admission rejected gold draft: {}", adm.detail);
    }
    Ok(())
}

pub(super) fn verify_frame_collision_root(
    root: &X44Root,
    strict_desc: &SpecFrameDescriptor,
    store: &TwoClockStore,
    spec: &RootBitemporalSpec,
    pkt_post: &AsOfEvidencePacket,
) -> Result<(bool, bool)> {
    let fc = root.frame_collision.as_ref().context("missing FrameCollisionSpec")?;
    let coll = FrameCollisionPolicy::new(&fc.distinguishing_var.name, [&fc.authority_key]);
    let d_e = coll.evaluate(strict_desc, pkt_post, None);
    let epoch_e_ok = matches!(
        d_e,
        FrameCollisionDecision::AbstainUnmodeled { ref var, epoch: 1, .. }
            if var == &fc.distinguishing_var.name
    );

    let frame_e1 = strict_desc
        .amend_with_var(fc.distinguishing_var.clone(), &fc.authority_key)
        .map_err(|e| anyhow::anyhow!(e))?;
    let unauth_am =
        FrameAmendment::build(strict_desc, &frame_e1, fc.distinguishing_var.clone(), "rogue");
    let auth_am = FrameAmendment::build(
        strict_desc,
        &frame_e1,
        fc.distinguishing_var.clone(),
        &fc.authority_key,
    );
    let pkt_e1_missing = AsOfEvidencePacket::from_two_clock_store(
        &frame_e1, store, &spec.subject, T_HIST, T_HIST, None,
    )?;
    let pkt_e1_obs = AsOfEvidencePacket::from_two_clock_store(
        &frame_e1, store, &spec.subject, T_POST, T_POST, None,
    )?;

    let unauth_dec = coll.evaluate(&frame_e1, &pkt_e1_obs, Some(&unauth_am));
    let miss_dec = coll.evaluate(&frame_e1, &pkt_e1_missing, Some(&auth_am));
    let ground_dec = coll.evaluate(&frame_e1, &pkt_e1_obs, Some(&auth_am));
    let e1_z3_ok = verify_frame_e1_surface_ir(
        &frame_e1,
        &fc.epoch_e_plus_1_surface_ir_panel,
        &pkt_e1_obs,
    )
    .is_ok();

    let epoch_e1_ok = matches!(
        unauth_dec,
        FrameCollisionDecision::AbstainUnauthorizedAmendment { .. }
    ) && matches!(
        miss_dec,
        FrameCollisionDecision::AbstainMissingObservation { .. }
    ) && matches!(ground_dec, FrameCollisionDecision::Grounded { epoch: 2, .. })
        && e1_z3_ok;
    Ok((epoch_e_ok, epoch_e1_ok))
}

fn verify_frame_e1_surface_ir(
    frame_e1: &SpecFrameDescriptor,
    sir_e1: &SurfaceIrProposal,
    pkt_e1: &AsOfEvidencePacket,
) -> Result<()> {
    let LowerOutcome::Lowered(lowered) = lower_to_core_cir(sir_e1, frame_e1) else {
        bail!("epoch e+1 SurfaceIR failed to lower");
    };
    let val = pkt_e1.to_valuation(frame_e1)?;
    let a = eval_surface_ir(sir_e1, frame_e1, &val).map_err(|e| anyhow::anyhow!(e))?;
    let b = lowered
        .descriptor_proposal
        .eval_spec(frame_e1, &val)
        .map_err(|e| anyhow::anyhow!(e))?;
    if a != b {
        bail!("epoch e+1 evaluator mismatch");
    }
    let mut z3 = Z3Session::verify_default(frame_e1.smt_vars(), frame_e1.domain_smt2())?;
    let spec = SmtSpec {
        public_vars: frame_e1.smt_vars(),
        aux_decls: String::new(),
        domain_expr: frame_e1.domain_smt2(),
        old_expr: surface_proposal_to_smt2(sir_e1, frame_e1).map_err(|e| anyhow::anyhow!(e))?,
        new_expr: lowered
            .descriptor_proposal
            .spec_smt2(frame_e1)
            .map_err(|e| anyhow::anyhow!(e))?,
    };
    let (rep, _, _) = z3.verify_diff_with_models(
        FrameVersion::v1(1),
        (sir_e1.content_digest(), sir_e1.content_digest()),
        &spec,
        |u| frame_e1.eval_domain(u),
        |u| eval_surface_ir(sir_e1, frame_e1, u).unwrap_or(false),
        |u| lowered.descriptor_proposal.eval_spec(frame_e1, u).unwrap_or(false),
    )?;
    if rep.diff_class != DiffClass::Equivalent {
        bail!("epoch e+1 Z3 mismatch: {:?}", rep.diff_class);
    }
    let proj = DescriptorBoolProjection::compile(
        frame_e1,
        &lowered.descriptor_proposal,
        &lowered.descriptor_proposal,
    )
    .map_err(|e| anyhow::anyhow!(e))?;
    let vr = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1),
        sir_e1.content_digest(),
        sir_e1.content_digest(),
        &proj.d_circuit,
        &proj.o_circuit,
        &proj.n_circuit,
        None,
    )?;
    if vr.diff_class != DiffClass::Equivalent {
        bail!("epoch e+1 Varisat mismatch");
    }
    Ok(())
}
