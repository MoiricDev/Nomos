//! Blade GPU slot runner for Study X-41 (`x41-smoke`, `x41-dev`, `x41-legacy-dev`, `x41-confirm`).
#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use leonardo_lexical::admission::{AdmissionMode, admit_draft_session};
use leonardo_lexical::benchmark::Split;
use leonardo_lexical::cir::{domain_smt2, public_smt_vars};
use leonardo_lexical::x41::{
    X41MenuArmFile, X41MenuCaseRecord, X41RawDraft, X41SingleArmFile, X41SingleCaseRecord,
    quotient_menu_case, should_invoke_witness_judge,
};
use leonardo_verify::z3_pool::Z3Session;
use serde_json::Value;

use crate::mistral_srv::MistralServer;
use crate::runner_assets::{ExportedCaseDoc, ExportedPromptsDoc};
use crate::sys_metrics::current_cgroup_dir;
use crate::x41_manifest::{
    BLADE_VRAM_CAP_BYTES, X41ArmWall, X41GpuManifest, X41SlotReceipt, load_x41_manifest,
    verify_x41_assets, verify_x41_confirm_nomination,
};
use crate::x41_srv::{
    GenParams, chat_messages, complete_batch_concurrent, complete_custom, complete_delayed_mask,
    invoke_witness_judge, reply_to_draft,
};

const SMOKE_INDICES: [usize; 4] = [0, 1, 19, 25];

fn save_single_arm(
    out_dir: &Path,
    split: Split,
    arm_id: &str,
    m: &X41GpuManifest,
    prompts_sha: &str,
    records: Vec<X41SingleCaseRecord>,
    t0: Instant,
) -> Result<X41ArmWall> {
    let errors = records.iter().filter(|r| r.draft.error.is_some()).count();
    let count = records.len();
    let doc = X41SingleArmFile {
        schema: "leonardo.x41.single_arm.v1".to_string(),
        split,
        arm_id: arm_id.to_string(),
        model_id: m.model_id.clone(),
        weights_sha256: m.merged_weights_sha256.clone(),
        uqff_sha256: m.uqff_sha256.clone(),
        prompts_sha256: prompts_sha.to_string(),
        deadline_ms: m.deadline_ms,
        cases: records,
    };
    fs::write(out_dir.join(format!("arm_{arm_id}.json")), serde_json::to_vec_pretty(&doc)?)?;
    Ok(X41ArmWall {
        arm_id: arm_id.to_string(),
        wall_ms: t0.elapsed().as_secs_f64() * 1000.0,
        count,
        errors,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_single_arm(
    srv: &mut MistralServer,
    z3: &mut Z3Session,
    split: Split,
    arm_id: &str,
    decoding_mode: &str,
    sys: &str,
    cases: &[ExportedCaseDoc],
    m: &X41GpuManifest,
    schema: Option<&Value>,
    max_tokens: u32,
    prompts_sha: &str,
    out_dir: &Path,
) -> Result<X41ArmWall> {
    let t0 = Instant::now();
    let mut records = Vec::with_capacity(cases.len());
    for c in cases {
        let msgs = chat_messages(sys, &c.user_prompt);
        let reply = complete_custom(
            srv,
            &msgs,
            &GenParams {
                temperature: 0.0,
                top_p: None,
                seed: 42,
                max_tokens,
                schema: schema.map(|s| ("cir_proposal", s)),
                timeout_secs: 20,
            },
        );
        let draft = reply_to_draft(&c.public.cluster_id, &m.model_id, decoding_mode, reply);
        let admission = admit_draft_session(&c.public, &draft, AdmissionMode::Witness, z3);
        records.push(X41SingleCaseRecord { cluster_id: c.public.cluster_id.clone(), draft, admission });
    }
    save_single_arm(out_dir, split, arm_id, m, prompts_sha, records, t0)
}

#[allow(clippy::too_many_arguments)]
fn run_delayed_arm(
    srv: &mut MistralServer,
    z3: &mut Z3Session,
    split: Split,
    sys: &str,
    cases: &[ExportedCaseDoc],
    m: &X41GpuManifest,
    cir_schema: &Value,
    prompts_sha: &str,
    out_dir: &Path,
) -> Result<X41ArmWall> {
    let t0 = Instant::now();
    let mut records = Vec::with_capacity(cases.len());
    for c in cases {
        let draft = complete_delayed_mask(
            srv,
            sys,
            &c.user_prompt,
            cir_schema,
            &c.public.cluster_id,
            &m.model_id,
        );
        let admission = admit_draft_session(&c.public, &draft, AdmissionMode::Witness, z3);
        records.push(X41SingleCaseRecord { cluster_id: c.public.cluster_id.clone(), draft, admission });
    }
    save_single_arm(out_dir, split, "delayed_mask", m, prompts_sha, records, t0)
}

#[allow(clippy::too_many_arguments)]
fn run_menu_arm(
    srv: &mut MistralServer,
    z3: &mut Z3Session,
    split: Split,
    arm_id: &str,
    sys: &str,
    cases: &[ExportedCaseDoc],
    m: &X41GpuManifest,
    specs: &[GenParams<'_>],
    allow_judge: bool,
    prompts_sha: &str,
    out_dir: &Path,
) -> Result<X41ArmWall> {
    let t0 = Instant::now();
    let mut records = Vec::with_capacity(cases.len());
    let mut errors = 0_usize;

    for c in cases {
        let msgs = chat_messages(sys, &c.user_prompt);
        let (replies, batch_wall_ms) = complete_batch_concurrent(srv, &msgs, specs);
        let t_adm0 = Instant::now();
        let mut raw_drafts = Vec::with_capacity(replies.len());
        for (i, (rep, spec)) in replies.into_iter().zip(specs.iter()).enumerate() {
            if rep.error.is_some() {
                errors += 1;
            }
            let fd = reply_to_draft(&c.public.cluster_id, &m.model_id, "constrained", rep);
            let adm = admit_draft_session(&c.public, &fd, AdmissionMode::Witness, z3);
            raw_drafts.push(X41RawDraft {
                draft_index: i,
                temperature: spec.temperature,
                seed: spec.seed,
                draft: fd,
                admission: adm,
            });
        }
        let adm_ms = t_adm0.elapsed().as_secs_f64() * 1000.0;
        let quotient = quotient_menu_case(&c.public, &raw_drafts, m.deadline_ms, z3);
        let menu_wall_ms = batch_wall_ms + adm_ms + quotient.z3_quotient_ms;

        let judge = if allow_judge && should_invoke_witness_judge(&quotient) {
            let j = invoke_witness_judge(srv, &c.public, &quotient);
            if j.error.is_some() {
                errors += 1;
            }
            Some(j)
        } else {
            None
        };
        records.push(X41MenuCaseRecord {
            cluster_id: c.public.cluster_id.clone(),
            drafts: raw_drafts,
            quotient,
            judge,
            menu_wall_ms,
        });
    }

    let count = records.len();
    let doc = X41MenuArmFile {
        schema: "leonardo.x41.menu_arm.v1".to_string(),
        split,
        arm_id: arm_id.to_string(),
        model_id: m.model_id.clone(),
        weights_sha256: m.merged_weights_sha256.clone(),
        uqff_sha256: m.uqff_sha256.clone(),
        prompts_sha256: prompts_sha.to_string(),
        deadline_ms: m.deadline_ms,
        cases: records,
    };
    fs::write(out_dir.join(format!("arm_{arm_id}.json")), serde_json::to_vec_pretty(&doc)?)?;
    Ok(X41ArmWall { arm_id: arm_id.to_string(), wall_ms: t0.elapsed().as_secs_f64() * 1000.0, count, errors })
}

pub fn run_x41_slot(slot: &str, out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)?;
    let m = load_x41_manifest()?;
    let (expected_split, prompts_key, is_smoke) = match slot {
        "x41-smoke" => (Split::X41Dev, "x41_dev", true),
        "x41-dev" => (Split::X41Dev, "x41_dev", false),
        "x41-legacy-dev" => (Split::Dev, "legacy_dev", false),
        "x41-confirm" => {
            let _nom = verify_x41_confirm_nomination(&m)?;
            (Split::X41Confirm, "x41_confirm", false)
        }
        _ => bail!("unsupported X-41 slot `{slot}`"),
    };
    let (prompts_path, prompts_sha) = verify_x41_assets(&m, slot, prompts_key)?;
    let prompts: ExportedPromptsDoc = serde_json::from_slice(&fs::read(&prompts_path)?)?;
    if prompts.split != expected_split {
        bail!("prompts split {:?} != expected {:?}", prompts.split, expected_split);
    }
    let cases: Vec<ExportedCaseDoc> = if is_smoke {
        SMOKE_INDICES.iter().filter_map(|&idx| prompts.cases.get(idx).cloned()).collect()
    } else {
        prompts.cases
    };
    if cases.is_empty() {
        bail!("no cases loaded for slot `{slot}`");
    }

    let log_path = out_dir.join("server.log");
    let mut srv = MistralServer::start_configured(
        Path::new(&m.engine_bin),
        Path::new(&m.model_dir),
        None,
        None,
        Some(&m.uqff_file),
        m.kv_tokens,
        &prompts.cir_json_schema,
        &log_path,
        current_cgroup_dir(),
        m.max_seqs,
        m.prefix_cache_n,
    )?;

    let warm_msgs = chat_messages(&prompts.system_prompt, &cases[0].user_prompt);
    let _ = complete_custom(
        &mut srv,
        &warm_msgs,
        &GenParams {
            temperature: 0.0,
            top_p: None,
            seed: 42,
            max_tokens: 32,
            schema: Some(("cir_proposal", &prompts.cir_json_schema)),
            timeout_secs: 20,
        },
    );

    let mut z3 = Z3Session::verify_default(public_smt_vars(), domain_smt2())
        .context("init Z3Session for runner_x41")?;
    let schema_ref = &prompts.cir_json_schema;
    let sys = &prompts.system_prompt;

    let sham_specs = [0_usize; 3].map(|_| GenParams {
        temperature: 0.0,
        top_p: None,
        seed: 42,
        max_tokens: 180,
        schema: Some(("cir_proposal", schema_ref)),
        timeout_secs: 25,
    });
    let menu_specs = [
        GenParams { temperature: 0.0, top_p: None, seed: 42, max_tokens: 180, schema: Some(("cir_proposal", schema_ref)), timeout_secs: 25 },
        GenParams { temperature: 0.7, top_p: Some(0.95), seed: 101, max_tokens: 180, schema: Some(("cir_proposal", schema_ref)), timeout_secs: 25 },
        GenParams { temperature: 0.9, top_p: Some(0.95), seed: 202, max_tokens: 180, schema: Some(("cir_proposal", schema_ref)), timeout_secs: 25 },
    ];

    let arms = vec![
        run_single_arm(&mut srv, &mut z3, expected_split, "k1_greedy", "constrained", sys, &cases, &m, Some(schema_ref), 180, &prompts_sha, out_dir)?,
        run_single_arm(&mut srv, &mut z3, expected_split, "free_greedy", "free", sys, &cases, &m, None, 220, &prompts_sha, out_dir)?,
        run_delayed_arm(&mut srv, &mut z3, expected_split, sys, &cases, &m, schema_ref, &prompts_sha, out_dir)?,
        run_menu_arm(&mut srv, &mut z3, expected_split, "sham_repeat3", sys, &cases, &m, &sham_specs, false, &prompts_sha, out_dir)?,
        run_menu_arm(&mut srv, &mut z3, expected_split, "menu3", sys, &cases, &m, &menu_specs, true, &prompts_sha, out_dir)?,
    ];

    let cold_load_ms = srv.cold_load_ms;
    let peak_vram_bytes = srv.peak_vram_bytes;
    let peak_ram_bytes = srv.peak_ram_bytes;
    let final_vram_bytes = srv.shutdown();
    let vram_cap_ok = peak_vram_bytes <= BLADE_VRAM_CAP_BYTES;
    let zero_retained_vram_ok = final_vram_bytes == 0;

    let receipt = X41SlotReceipt {
        schema: "violet-x41-slot-receipt-v1".to_string(),
        slot: slot.to_string(),
        model_id: m.model_id,
        max_seqs: m.max_seqs,
        prefix_cache_n: m.prefix_cache_n,
        kv_tokens: m.kv_tokens,
        deadline_ms: m.deadline_ms,
        engine_sha256: m.engine_sha256,
        merged_weights_sha256: m.merged_weights_sha256,
        uqff_sha256: m.uqff_sha256,
        prompts_sha256: prompts_sha,
        cold_load_ms,
        peak_vram_bytes,
        peak_ram_bytes,
        final_vram_bytes,
        vram_cap_bytes: BLADE_VRAM_CAP_BYTES,
        vram_cap_ok,
        zero_retained_vram_ok,
        arms,
    };
    fs::write(out_dir.join("receipt.json"), serde_json::to_vec_pretty(&receipt)?)?;
    if !vram_cap_ok || !zero_retained_vram_ok {
        bail!("VRAM hygiene failure: peak={peak_vram_bytes}B (cap={BLADE_VRAM_CAP_BYTES}B), final={final_vram_bytes}B");
    }
    Ok(())
}
