//! Native `B0Lexical` (all 4 `StudyDomain`s) & `MistralSafetensors` (`B5` Qwen2.5-Coder-0.5B,
//! `B6` open-dcoder-0.5B) backends for `run-eval-ladder` (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::path::Path;

use anyhow::{Context, Result};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::x44_study::StudyDomain;
use leonardo_lexical::x45_study::X45StudyPromptsDoc;
use leonardo_lexical::x46_barb::X46EvalRepr;
use leonardo_lexical::x46_barb::b0_lexical_domains::run_b0_study_case;

use crate::eval_ladder::LadderRungSpec;
use crate::eval_ladder_backends::{
    BackendRunArtifacts, LadderBackend, round3, run_mistral_uqff, verify_opt_sha,
    write_drafts_artifact,
};
use crate::eval_ladder_candle::run_barb_candle_cli;
use crate::eval_ladder_dcoder::run_opendcoder_diffusion;
use crate::eval_ladder_native::run_barb_burn_native;
use crate::mistral_srv::MistralServer;
use crate::sys_metrics::current_cgroup_dir;
use crate::x41_srv::{GenParams, chat_messages, complete_custom};
use crate::x47_few_shot::few_shot_h46a_block;

fn parse_repr(s: &str) -> X46EvalRepr {
    match s {
        "h46a" => X46EvalRepr::H46a,
        "compact_sir" => X46EvalRepr::CompactSir,
        _ => X46EvalRepr::DirectDnf,
    }
}

pub fn run_b0_lexical_backend(
    arm_id: &str,
    free_form: bool,
    doc: &X45StudyPromptsDoc,
    out_dir: &Path,
    suffix: &str,
) -> Result<BackendRunArtifacts> {
    let repr = parse_repr(&doc.representation);
    let mode = if free_form { "free" } else { "lexical" };
    let mut drafts = Vec::with_capacity(doc.cases.len());
    for case in &doc.cases {
        let dom = StudyDomain::from_frame_id(&case.domain).unwrap_or(StudyDomain::AccessControl);
        let mut d = run_b0_study_case(dom, &case.cluster_id, &case.user_prompt, repr);
        d.model_id = arm_id.to_string();
        drafts.push(d);
    }
    write_drafts_artifact(
        out_dir, arm_id, suffix, doc, mode, drafts, 0, 0, 0, false, None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_mistral_safetensors(
    arm_id: &str,
    free_form: bool,
    doc: &X45StudyPromptsDoc,
    out_dir: &Path,
    suffix: &str,
    engine_bin: &str,
    engine_sha256: Option<&str>,
    model_dir: &str,
    weights_sha256: Option<&str>,
    kv_tokens: usize,
    prefix_cache_n: usize,
    max_seqs: usize,
    max_tokens_override: Option<usize>,
    few_shot_train_examples: bool,
) -> Result<BackendRunArtifacts> {
    let engine_p = Path::new(engine_bin);
    let _ = verify_opt_sha(engine_p, engine_sha256, "mistralrs")?;
    let dir_p = Path::new(model_dir);
    let sf_p = dir_p.join("model.safetensors");
    if sf_p.is_file() || weights_sha256.is_some() {
        let _ = verify_opt_sha(&sf_p, weights_sha256, "safetensors-weights")?;
    }
    let log_path = out_dir.join(format!("{arm_id}.server.log"));
    let schema = doc.schemas.values().next().unwrap_or(&doc.cir_json_schema);
    let mut srv = match MistralServer::start_configured(
        engine_p,
        dir_p,
        None,
        None,
        None,
        kv_tokens,
        schema,
        &log_path,
        current_cgroup_dir(),
        max_seqs,
        prefix_cache_n,
    ) {
        Ok(s) => s,
        Err(_) => MistralServer::start_configured(
            engine_p,
            dir_p,
            None,
            None,
            None,
            kv_tokens,
            schema,
            &log_path,
            current_cgroup_dir(),
            max_seqs,
            0,
        )?,
    };

    let mode = if free_form { "free" } else { "constrained" };
    let max_tok = max_tokens_override.unwrap_or(if free_form { 384 } else { 220 }) as u32;
    let mut drafts = Vec::with_capacity(doc.cases.len());
    for case in &doc.cases {
        let params = if free_form {
            GenParams {
                temperature: 0.0,
                top_p: None,
                seed: 42,
                max_tokens: max_tok,
                schema: None,
                timeout_secs: 45,
            }
        } else {
            GenParams {
                temperature: 0.0,
                top_p: None,
                seed: 42,
                max_tokens: max_tok,
                schema: Some((
                    "x47_proposal",
                    doc.schemas
                        .get(&case.domain)
                        .context("missing domain schema")?,
                )),
                timeout_secs: 45,
            }
        };
        let user_content = if few_shot_train_examples
            && !free_form
            && doc.representation == "h46a"
            && let Some(dom) = StudyDomain::from_frame_id(&case.domain)
        {
            format!("{}\n\n{}", few_shot_h46a_block(dom), case.user_prompt)
        } else {
            case.user_prompt.clone()
        };
        let msgs = chat_messages(&doc.system_prompts[&case.domain], &user_content);
        let r = complete_custom(&mut srv, &msgs, &params);
        drafts.push(FrozenDraft {
            cluster_id: case.cluster_id.clone(),
            model_id: arm_id.into(),
            decoding_mode: mode.into(),
            raw_output: r.raw_output,
            latency_ms: round3(r.latency_ms),
            prompt_tokens: r.prompt_tokens,
            completion_tokens: r.completion_tokens,
            error: r.error,
            ticks: None,
        });
    }
    let (peak_vram, peak_ram) = (srv.peak_vram_bytes, srv.peak_ram_bytes);
    let final_vram = srv.shutdown();
    write_drafts_artifact(
        out_dir, arm_id, suffix, doc, mode, drafts, peak_vram, peak_ram, final_vram, false, None,
    )
}

pub(crate) fn dispatch_ladder_backend(
    rung: &LadderRungSpec,
    free_form: bool,
    doc: &X45StudyPromptsDoc,
    prompt_path: &Path,
    rung_dir: &Path,
) -> Result<BackendRunArtifacts> {
    match &rung.backend {
        LadderBackend::MistralUqff {
            engine_bin,
            engine_sha256,
            uqff_file,
            uqff_sha256,
            bf16_ckpt_dir,
            weights_sha256,
            train_receipt_sha256,
            kv_tokens,
            prefix_cache_n,
            max_seqs,
        } => run_mistral_uqff(
            &rung.arm_id,
            free_form,
            doc,
            rung_dir,
            &rung.prompt_key,
            engine_bin,
            engine_sha256,
            uqff_file,
            uqff_sha256,
            bf16_ckpt_dir.as_deref(),
            weights_sha256.as_deref(),
            train_receipt_sha256.as_deref(),
            *kv_tokens,
            *prefix_cache_n,
            *max_seqs,
        ),
        LadderBackend::BarbCandleCli {
            binary,
            binary_sha256,
            candle_rung,
            model_path,
            model_sha256,
            tokenizer_path,
            config_path,
            max_tokens,
            tool_context,
            batch_mode,
        } => run_barb_candle_cli(
            &rung.arm_id,
            free_form,
            doc,
            rung_dir,
            &rung.prompt_key,
            binary,
            binary_sha256.as_deref(),
            candle_rung,
            model_path,
            model_sha256.as_deref(),
            tokenizer_path,
            config_path.as_deref(),
            *max_tokens,
            tool_context.as_deref(),
            *batch_mode,
        ),
        LadderBackend::BarbBurnNative {
            binary,
            binary_sha256,
            backend_mode,
            accelerator,
            slab_path,
            slab_sha256,
            deliberation_steps,
            use_metron_stdio,
            prefix_mode,
            modernbert_dir,
            qwen_dir,
            checkpoint,
            freeform_max_tokens,
            extra_args,
        } => {
            let mut merged = Vec::new();
            for (flag, opt) in [
                ("--prefix-mode", prefix_mode.as_deref()),
                ("--modernbert-dir", modernbert_dir.as_deref()),
                ("--qwen-dir", qwen_dir.as_deref()),
                ("--checkpoint", checkpoint.as_deref()),
            ] {
                if let Some(v) = opt {
                    merged.push(flag.into());
                    merged.push(v.into());
                }
            }
            if let Some(m) = freeform_max_tokens {
                merged.push("--freeform-max-tokens".into());
                merged.push(m.to_string());
            }
            merged.extend(extra_args.iter().cloned());
            run_barb_burn_native(
                &rung.arm_id,
                free_form,
                doc,
                prompt_path,
                rung_dir,
                &rung.prompt_key,
                binary,
                binary_sha256.as_deref(),
                backend_mode,
                accelerator,
                slab_path.as_deref(),
                slab_sha256.as_deref(),
                *deliberation_steps,
                *use_metron_stdio,
                &merged,
            )
        }
        LadderBackend::B0Lexical {} => {
            run_b0_lexical_backend(&rung.arm_id, free_form, doc, rung_dir, &rung.prompt_key)
        }
        LadderBackend::MistralSafetensors {
            engine_bin,
            engine_sha256,
            model_dir,
            weights_sha256,
            kv_tokens,
            prefix_cache_n,
            max_seqs,
            max_tokens,
            few_shot_train_examples,
        } => run_mistral_safetensors(
            &rung.arm_id,
            free_form,
            doc,
            rung_dir,
            &rung.prompt_key,
            engine_bin,
            engine_sha256.as_deref(),
            model_dir,
            weights_sha256.as_deref(),
            *kv_tokens,
            *prefix_cache_n,
            *max_seqs,
            *max_tokens,
            *few_shot_train_examples,
        ),
        LadderBackend::OpenDcoderDiffusion {
            model_dir,
            weights_sha256,
            max_new_tokens,
            steps,
            few_shot_train_examples,
        } => run_opendcoder_diffusion(
            &rung.arm_id,
            free_form,
            doc,
            rung_dir,
            &rung.prompt_key,
            model_dir,
            weights_sha256.as_deref(),
            *max_new_tokens,
            *steps,
            *few_shot_train_examples,
        ),
    }
}
