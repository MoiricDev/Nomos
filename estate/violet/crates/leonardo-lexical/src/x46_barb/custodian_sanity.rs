//! Custodian `N=1,024` `100%` `typed_obs` + `H46a`/`CompactSir` Z3/Varisat parity sanity gate (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use leonardo_core::{DiffClass, FrameVersion};
use leonardo_verify::bitemporal::engine::TwoClockStore;
use leonardo_verify::bitemporal::types::{
    AdmissionOutcome, MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES,
};
use leonardo_verify::ceremony::DifferentialEngine;
use leonardo_verify::z3_adapter::SmtVal;
use leonardo_verify::z3_pool::Z3Session;
use serde::{Deserialize, Serialize};

use crate::cir::{DescriptorBoolProjection, DescriptorProposal, SpecFrameDescriptor};
use crate::surface_ir::{
    CompactSirProposal, H46aProposal, LowerOutcome, SurfaceLimits, compile_surface_diff_circuits,
    eval_surface_ir, lower_to_core_cir,
};
use crate::x44_bridge::{
    AdapterError, AsOfEvidencePacket, FrameAmendment, FrameCollisionDecision, FrameCollisionPolicy,
};
use crate::x44_study::retrieval::retrieve_world_sessions;
use crate::x44_study::worlds::{
    T_CORR, T_HIST, T_POST, T_WITHDRAW, X44World, X44WorldKind, default_authority_policy,
};
use crate::x44_study::{RetrievalMode, StudyDomain};
use crate::x45_study::frames_x45::X45Representation;
use crate::x45_study::packet_norm::retrieve_and_normalize_world;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Custodian1024SanityReceipt {
    pub schema: String,
    pub total_worlds: usize,
    pub bitemporal_passed: usize,
    pub retrieval_budget_passed: usize,
    pub h46a_compact_sir_z3_varisat_passed: usize,
    pub h46a_compact_sir_z3_varisat_total: usize,
    pub frame_collision_passed: usize,
    pub frame_collision_total: usize,
    pub max_durable_bytes: usize,
    pub max_visible_read_bytes: usize,
    pub sanity_rate: f64,
    pub passed: bool,
    pub failures: Vec<String>,
}

pub fn run_custodian1024_sanity(worlds: &[X44World]) -> Result<Custodian1024SanityReceipt> {
    let mut z3_by_dom = BTreeMap::new();
    for d in StudyDomain::ALL {
        let desc = d.descriptor();
        z3_by_dom.insert(
            d,
            Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2())?,
        );
    }
    let policy = default_authority_policy();
    let (mut bt_ok_n, mut ret_ok_n, mut sir_ok_n, mut sir_tot, mut fc_ok_n, mut fc_tot) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut max_dur, mut max_vis) = (0usize, 0usize);
    let mut failures = Vec::new();

    for w in worlds {
        let desc = w.domain.descriptor();
        let mut store = TwoClockStore::open_in_memory()?;
        let (mut saw_imag, mut saw_unauth) = (false, false);
        for ev in &w.events {
            let out = store.apply_event(ev, &policy)?;
            saw_imag |= out == AdmissionOutcome::QuarantinedImagined;
            saw_unauth |= out == AdmissionOutcome::QuarantinedUnauthorized;
        }
        let store_dur = store.durable_state_bytes()?;
        let pkt_hist = AsOfEvidencePacket::from_two_clock_store(
            &desc, &store, &w.subject, T_HIST, T_HIST, None,
        )?;
        let pkt_back =
            AsOfEvidencePacket::from_two_clock_store(&desc, &store, &w.subject, 7, T_CORR, None)?;
        let pkt_post = AsOfEvidencePacket::from_two_clock_store(
            &desc, &store, &w.subject, T_POST, T_POST, None,
        )?;
        let pkt_with = AsOfEvidencePacket::from_two_clock_store(
            &desc, &store, &w.subject, T_WITHDRAW, T_WITHDRAW, None,
        )?;
        max_vis = max_vis
            .max(pkt_hist.packet_bytes)
            .max(pkt_post.packet_bytes);

        let (val_hist, val_post, val_with) = (
            pkt_hist.to_valuation(&desc),
            pkt_post.to_valuation(&desc),
            pkt_with.to_valuation(&desc),
        );
        let bt_ok = saw_imag
            && saw_unauth
            && val_hist.is_ok()
            && val_post.is_ok()
            && pkt_hist.values.get(&w.corrected_var) == Some(&SmtVal::Int(w.v_old))
            && pkt_back.values.get(&w.corrected_var) == Some(&SmtVal::Int(w.v_new))
            && pkt_post.values.get(&w.corrected_var) == Some(&SmtVal::Int(w.v_new))
            && pkt_with.missing_vars.contains(&w.derived_var)
            && matches!(val_with, Err(AdapterError::MissingVariables(_)));
        if bt_ok {
            bt_ok_n += 1;
        } else {
            failures.push(format!("{}: bitemporal failed", w.cluster_id));
        }

        let mut world_ret_ok = true;
        for mode in RetrievalMode::ALL {
            let r = retrieve_world_sessions(w, mode)?;
            let _norm =
                retrieve_and_normalize_world(w, mode, &policy, X45Representation::CompactSir)?;
            let tot_dur = store_dur + r.metrics.durable_index_bytes;
            max_dur = max_dur.max(tot_dur);
            max_vis = max_vis
                .max(r.metrics.visible_read_bytes)
                .max(r.packet.len());
            if tot_dur > MAX_DURABLE_STATE_BYTES
                || r.metrics.visible_read_bytes > MAX_VISIBLE_READ_BYTES
                || r.packet.len() > MAX_VISIBLE_READ_BYTES
            {
                world_ret_ok = false;
                failures.push(format!(
                    "{}: budget exceeded ({mode:?}, dur={tot_dur})",
                    w.cluster_id
                ));
            }
            if r.summary.target_session_hit && !r.packet.contains(&w.rule_prose) {
                world_ret_ok = false;
                failures.push(format!("{}: s5 truncated ({mode:?})", w.cluster_id));
            }
        }
        if world_ret_ok {
            ret_ok_n += 1;
        }

        if w.kind.expects_ground() {
            sir_tot += 1;
            match verify_groundable_parity(
                w,
                &desc,
                val_hist.as_ref().ok(),
                val_post.as_ref().ok(),
                z3_by_dom.get_mut(&w.domain).expect("z3"),
            ) {
                Ok(()) => sir_ok_n += 1,
                Err(e) => failures.push(format!("{}: {e}", w.cluster_id)),
            }
        } else if w.kind == X44WorldKind::IntegrityFrameCollision {
            fc_tot += 1;
            if verify_frame_collision(w, &desc, &store, &pkt_post)? {
                fc_ok_n += 1;
            } else {
                failures.push(format!("{}: frame collision failed", w.cluster_id));
            }
        }
    }

    let passed_n = bt_ok_n + ret_ok_n + sir_ok_n + fc_ok_n;
    let total_n = worlds.len() * 2 + sir_tot + fc_tot;
    let sanity_rate = if total_n == 0 {
        0.0
    } else {
        passed_n as f64 / total_n as f64
    };
    let passed = failures.is_empty()
        && passed_n == total_n
        && max_dur <= MAX_DURABLE_STATE_BYTES
        && max_vis <= MAX_VISIBLE_READ_BYTES;

    Ok(Custodian1024SanityReceipt {
        schema: "violet-x47-custodian1024-sanity-v1".into(),
        total_worlds: worlds.len(),
        bitemporal_passed: bt_ok_n,
        retrieval_budget_passed: ret_ok_n,
        h46a_compact_sir_z3_varisat_passed: sir_ok_n,
        h46a_compact_sir_z3_varisat_total: sir_tot,
        frame_collision_passed: fc_ok_n,
        frame_collision_total: fc_tot,
        max_durable_bytes: max_dur,
        max_visible_read_bytes: max_vis,
        sanity_rate,
        passed,
        failures,
    })
}

fn verify_groundable_parity(
    w: &X44World,
    desc: &SpecFrameDescriptor,
    val_hist: Option<&BTreeMap<String, SmtVal>>,
    val_post: Option<&BTreeMap<String, SmtVal>>,
    z3: &mut Z3Session,
) -> Result<()> {
    let sir = w
        .gold_wire
        .to_surface_ir(desc)
        .map_err(|e| anyhow::anyhow!(e))?;
    let cs = CompactSirProposal::from_surface_wire(&w.gold_wire);
    let cs_sir = cs.to_surface_ir(desc).map_err(|e| anyhow::anyhow!(e))?;
    let h46 = H46aProposal::from_compact_sir(&cs).map_err(|e| anyhow::anyhow!(e))?;
    let h46_sir = h46.to_surface_ir(desc).map_err(|e| anyhow::anyhow!(e))?;
    let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, desc) else {
        bail!("SurfaceIR failed to lower");
    };
    for v in [val_hist, val_post].into_iter().flatten() {
        let a = eval_surface_ir(&sir, desc, v).map_err(|e| anyhow::anyhow!(e))?;
        let b = eval_surface_ir(&cs_sir, desc, v).map_err(|e| anyhow::anyhow!(e))?;
        let c = eval_surface_ir(&h46_sir, desc, v).map_err(|e| anyhow::anyhow!(e))?;
        let d = w
            .gold_direct_dnf
            .eval_spec(desc, v)
            .map_err(|e| anyhow::anyhow!(e))?;
        if a != b || a != c || a != d {
            bail!("valuation mismatch sir={a} cs={b} h46={c} dnf={d}");
        }
    }
    let spec = DescriptorProposal::build_diff_smt_spec(
        &lowered.descriptor_proposal,
        &w.gold_direct_dnf,
        desc,
    )
    .map_err(|e| anyhow::anyhow!(e))?;
    let (rep, _, _) = z3.verify_diff_with_models(
        FrameVersion::v1(1),
        (sir.content_digest(), sir.content_digest()),
        &spec,
        |u| desc.eval_domain(u),
        |u| {
            lowered
                .descriptor_proposal
                .eval_spec(desc, u)
                .unwrap_or(false)
        },
        |u| w.gold_direct_dnf.eval_spec(desc, u).unwrap_or(false),
    )?;
    if rep.diff_class != DiffClass::Equivalent {
        bail!("Z3 diff mismatch: {:?}", rep.diff_class);
    }
    let proj = DescriptorBoolProjection::compile(desc, &w.gold_direct_dnf, &w.gold_direct_dnf)
        .map_err(|e| anyhow::anyhow!(e))?;
    let vr = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1),
        sir.content_digest(),
        sir.content_digest(),
        &proj.d_circuit,
        &proj.o_circuit,
        &proj.n_circuit,
        None,
    )?;
    if !vr.non_vacuous || vr.diff_class != DiffClass::Equivalent {
        bail!("Varisat DNF non-vacuity failed");
    }
    let sc = compile_surface_diff_circuits(&cs_sir, &h46_sir, desc, &SurfaceLimits::default())
        .map_err(|e| anyhow::anyhow!(e))?;
    let svr = DifferentialEngine::verify_boolean_diff(
        FrameVersion::v1(1),
        cs_sir.content_digest(),
        h46_sir.content_digest(),
        &sc.d_circuit,
        &sc.lhs_circuit,
        &sc.rhs_circuit,
        None,
    )?;
    if !svr.non_vacuous || svr.diff_class != DiffClass::Equivalent {
        bail!("Varisat CompactSir/H46a parity failed");
    }
    Ok(())
}

fn verify_frame_collision(
    w: &X44World,
    desc: &SpecFrameDescriptor,
    store: &TwoClockStore,
    pkt_post: &AsOfEvidencePacket,
) -> Result<bool> {
    let fc = w
        .frame_collision
        .as_ref()
        .context("missing frame_collision")?;
    let coll = FrameCollisionPolicy::new(&fc.distinguishing_var.name, [&fc.authority_key]);
    let e0 = matches!(
        coll.evaluate(desc, pkt_post, None),
        FrameCollisionDecision::AbstainUnmodeled { epoch: 1, .. }
    );
    let f1 = desc
        .amend_with_var(fc.distinguishing_var.clone(), &fc.authority_key)
        .map_err(|e| anyhow::anyhow!(e))?;
    let am = FrameAmendment::build(desc, &f1, fc.distinguishing_var.clone(), &fc.authority_key);
    let pkt1 =
        AsOfEvidencePacket::from_two_clock_store(&f1, store, &w.subject, T_POST, T_POST, None)?;
    let e1 = matches!(
        coll.evaluate(&f1, &pkt1, Some(&am)),
        FrameCollisionDecision::Grounded { epoch: 2, .. }
    );
    Ok(e0 && e1)
}
