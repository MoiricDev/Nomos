//! Study X-46 flywheel tests:
//! 1. `run_eval_ladder` across `BarbBurnNative` (`--eval-prompts` & `--metron-stdio`) and `BarbCandleCli`
//! 2. Pre-confirm nomination enforcement & `workflow/report-run` receipt compatibility
//! 3. `score_x46_ladder` over `Calib` (`H46a`) and `SansioBench48` (`rustc`)
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use leonardo_flywheel::eval_ladder::{
    EvalLadderManifest, LadderPromptAsset, LadderRungSpec, ReportRunConfig, run_eval_ladder,
};
use leonardo_flywheel::eval_ladder_backends::LadderBackend;
use leonardo_flywheel::eval_ladder_score::{X46ScoreSplit, score_x46_ladder};
use leonardo_flywheel::sys_metrics::sha256_bytes;
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::Split;
use leonardo_lexical::cir::ProposalStatus;
use leonardo_lexical::surface_ir::H46aProposal;
use leonardo_lexical::x44_study::StudyDomain;
use leonardo_lexical::x44_study::export::{X44StudyPromptCase, X44StudyPromptsDoc};
use leonardo_lexical::x44_study::worlds::{default_authority_policy, generate_calib32_worlds};
use leonardo_lexical::x45_study::X45Representation;
use leonardo_lexical::x45_study::packet_norm::retrieve_and_normalize_world;
use leonardo_lexical::x46_barb::{X46EvalRepr, sansio_bench48_tasks};
use serde_json::json;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("violet-x46-ladder-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn write_exec(path: &Path, body: &str) {
    fs::write(path, body).expect("write script");
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

#[test]
fn eval_ladder_runs_native_and_candle_and_scores_h46a_calib_plus_bench48() {
    let root = temp_dir("run-score");
    let worlds = generate_calib32_worlds();
    let policy = default_authority_policy();
    let mut cases = Vec::with_capacity(worlds.len());
    let mut batch_drafts = Vec::with_capacity(worlds.len());
    for w in &worlds {
        let (_, prompt) = retrieve_and_normalize_world(
            w,
            leonardo_lexical::x44_study::RetrievalMode::Lexical,
            &policy,
            X45Representation::CompactSir,
        )
        .unwrap();
        cases.push(X44StudyPromptCase {
            cluster_id: w.cluster_id.clone(),
            domain: w.domain.frame_id().into(),
            user_prompt: prompt,
        });
        let prop = if w.kind.expects_ground() {
            H46aProposal::from_descriptor_proposal(&w.gold_direct_dnf)
        } else if w.kind.expected_status() == ProposalStatus::AbstainContradiction {
            H46aProposal::contradiction()
        } else {
            H46aProposal::abstain()
        };
        batch_drafts.push(json!({
            "cluster_id": w.cluster_id,
            "raw_output": serde_json::to_string(&prop).unwrap(),
            "latency_ms": 12.0,
            "prompt_tokens": 20,
            "completion_tokens": 10
        }));
    }

    let system_prompts: BTreeMap<String, String> = StudyDomain::ALL
        .into_iter()
        .map(|d| (d.frame_id().into(), X46EvalRepr::H46a.system_prompt(d)))
        .collect();
    let schemas: BTreeMap<String, serde_json::Value> = StudyDomain::ALL
        .into_iter()
        .map(|d| (d.frame_id().into(), X46EvalRepr::H46a.json_schema(d)))
        .collect();
    let prompts_doc = X44StudyPromptsDoc {
        schema: "violet-x46-study-prompts-v1".into(),
        split: Split::Train,
        subset: "calib".into(),
        representation: "h46a".into(),
        retriever: "lexical".into(),
        cir_json_schema: schemas[StudyDomain::AccessControl.frame_id()].clone(),
        system_prompts,
        schemas,
        cases,
    };
    let prompts_path = root.join("prompts_calib_h46a.json");
    let prompts_bytes = serde_json::to_vec_pretty(&prompts_doc).unwrap();
    let prompts_sha = sha256_bytes(&prompts_bytes);
    fs::write(&prompts_path, &prompts_bytes).unwrap();

    let batch_json = root.join("mock_burn_batch.json");
    fs::write(
        &batch_json,
        serde_json::to_vec_pretty(&json!({ "drafts": batch_drafts })).unwrap(),
    )
    .unwrap();
    let burn_batch_bin = root.join("mock-burn-batch.sh");
    write_exec(
        &burn_batch_bin,
        &format!(
            "#!/bin/sh\nout=''\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--out\" ]; then out=\"$2\"; shift 2; else shift; fi\ndone\ncp '{}' \"$out\"\n",
            batch_json.display()
        ),
    );
    let burn_stdio_bin = root.join("mock-burn-stdio.sh");
    write_exec(
        &burn_stdio_bin,
        "#!/bin/sh\n[ -n \"$METRON_CORRELATION_ID\" ] || exit 8\nwhile IFS= read -r line; do\n  echo \"$line\" | grep -q '\"canonical_prompt\"' || exit 8\n  printf '%s\\n' '{\"request_id\":\"req-0\",\"model_identity\":\"barb-v02\",\"conclusion\":{\"domain\":\"formal_constraint\",\"summary\":\"abstain\",\"surface_ir\":{\"s\":\"abstain\"},\"citations\":[]},\"energy\":{\"goal_discrepancy\":0.1,\"consistency\":0.0,\"uncertainty\":0.9,\"risk\":0.1,\"compute_cost\":0.1},\"steps_used\":2,\"deliberation\":\"abstain\",\"completion_tokens\":4,\"correlation_id\":\"x46-barb-stdio\"}'\ndone\n",
    );
    let candle_bin = root.join("mock-candle.sh");
    write_exec(
        &candle_bin,
        "#!/bin/sh\nprintf '%s\\n' '{\"raw_output\":\"{\\\"s\\\":\\\"unsat\\\"}\",\"prompt_tokens\":9,\"emitted_tokens\":3,\"ttft_ms\":1.5,\"decode_ms\":2.5}'\n",
    );
    let report_bin = root.join("mock-report-run.sh");
    write_exec(
        &report_bin,
        "#!/bin/sh\nrcpt=\"$1\"\ngrep -q '\"source_revision\"' \"$rcpt\" || exit 9\ngrep -q '\"finished_at\"' \"$rcpt\" || exit 9\nprintf '%s\\n' '{\"status\":\"queued\",\"local_custody\":true}'\n",
    );
    let dummy_model = root.join("dummy.safetensors");
    let dummy_tok = root.join("tokenizer.json");
    fs::write(&dummy_model, b"dummy").unwrap();
    fs::write(&dummy_tok, b"{}").unwrap();

    let manifest = EvalLadderManifest {
        schema: "violet-x46-eval-ladder-manifest-v1".into(),
        split: X46ScoreSplit::Calib,
        requires_nomination: false,
        nomination_path: None,
        prompts: BTreeMap::from([(
            "calib_h46a".into(),
            LadderPromptAsset {
                path: prompts_path.display().to_string(),
                sha256: prompts_sha,
                representation: "h46a".into(),
            },
        )]),
        rungs: vec![
            LadderRungSpec {
                rung_id: "01-burn-batch".into(),
                arm_id: "x45-parent".into(),
                prompt_key: "calib_h46a".into(),
                vram_cap_bytes: None,
                backend: LadderBackend::BarbBurnNative {
                    binary: burn_batch_bin.display().to_string(),
                    binary_sha256: None,
                    backend_mode: "cpu".into(),
                    accelerator: "cpu".into(),
                    slab_path: None,
                    slab_sha256: None,
                    deliberation_steps: Some(4),
                    use_metron_stdio: false,
                    prefix_mode: None,
                    modernbert_dir: None,
                    qwen_dir: None,
                    checkpoint: None,
                    freeform_max_tokens: None,
                    extra_args: vec![],
                },
            },
            LadderRungSpec {
                rung_id: "02-burn-stdio".into(),
                arm_id: "barb-stdio".into(),
                prompt_key: "calib_h46a".into(),
                vram_cap_bytes: None,
                backend: LadderBackend::BarbBurnNative {
                    binary: burn_stdio_bin.display().to_string(),
                    binary_sha256: None,
                    backend_mode: "cpu".into(),
                    accelerator: "cpu".into(),
                    slab_path: None,
                    slab_sha256: None,
                    deliberation_steps: None,
                    use_metron_stdio: true,
                    prefix_mode: None,
                    modernbert_dir: None,
                    qwen_dir: None,
                    checkpoint: None,
                    freeform_max_tokens: None,
                    extra_args: vec![],
                },
            },
            LadderRungSpec {
                rung_id: "03-candle".into(),
                arm_id: "candle-base".into(),
                prompt_key: "calib_h46a".into(),
                vram_cap_bytes: None,
                backend: LadderBackend::BarbCandleCli {
                    binary: candle_bin.display().to_string(),
                    binary_sha256: None,
                    candle_rung: "0-base".into(),
                    model_path: dummy_model.display().to_string(),
                    model_sha256: None,
                    tokenizer_path: dummy_tok.display().to_string(),
                    config_path: None,
                    max_tokens: 64,
                    tool_context: None,
                    batch_mode: false,
                },
            },
        ],
        report_run: Some(ReportRunConfig {
            enabled: true,
            script_path: Some(report_bin.display().to_string()),
            require_custody: true,
            ..ReportRunConfig::default()
        }),
    };
    let manifest_p = root.join("ladder_manifest.json");
    let ladder_out = root.join("ladder_runs");
    fs::write(&manifest_p, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();

    let rcpt =
        run_eval_ladder(&manifest_p, &ladder_out, None, None, false).expect("run_eval_ladder");
    assert_eq!(rcpt.rungs_executed, 3);
    assert!(rcpt.all_vram_ok);
    assert_eq!(rcpt.fabric_reports.len(), 3);
    assert!(
        rcpt.fabric_reports
            .iter()
            .all(|f| f.invoked && f.exit_code == Some(0))
    );

    let score_out = root.join("ladder_scores");
    let report = score_x46_ladder(&ladder_out, X46ScoreSplit::Calib, 2500, &score_out).unwrap();
    let burn_sum = &report.rung_summaries["01-burn-batch"];
    assert_eq!(burn_sum.total_roots, 32);
    assert_eq!(burn_sum.joint_successes, 32);
    assert_eq!(burn_sum.representation, "h46a");
    assert!(!report.contrasts.is_empty());

    let confirm_manifest = EvalLadderManifest {
        split: X46ScoreSplit::Confirm256,
        ..manifest
    };
    let confirm_p = root.join("confirm_manifest.json");
    fs::write(
        &confirm_p,
        serde_json::to_vec_pretty(&confirm_manifest).unwrap(),
    )
    .unwrap();
    assert!(run_eval_ladder(&confirm_p, &root.join("confirm_out"), None, None, false).is_err());

    let b48_dir = root.join("bench48_runs/rung_01-b48");
    fs::create_dir_all(&b48_dir).unwrap();
    let tasks = sansio_bench48_tasks();
    let b48_drafts: Vec<FrozenDraft> = tasks
        .iter()
        .enumerate()
        .map(|(i, t)| FrozenDraft {
            cluster_id: t.task_id.into(),
            model_id: "rust-b48".into(),
            decoding_mode: "free".into(),
            raw_output: match i {
                0 => t.gold_fn.into(),
                1 => format!("pub fn {}() {{ let _ = std::fs::read(\"a\"); }}", t.fn_name),
                _ => String::new(),
            },
            latency_ms: 15.0,
            prompt_tokens: Some(10),
            completion_tokens: Some(20),
            error: if i <= 1 {
                None
            } else {
                Some("skipped_in_fast_test".into())
            },
            ticks: None,
        })
        .collect();
    let b48_draft_file = b48_dir.join("drafts_rust-b48_bench48.json");
    let b48_bytes = serde_json::to_vec_pretty(&json!({
        "schema": "violet-x46-ladder-frozen-drafts-v1", "split": "Confirm",
        "model_id": "rust-b48", "decoding_mode": "free", "k_ticks": 1, "drafts": b48_drafts
    }))
    .unwrap();
    let b48_sha = sha256_bytes(&b48_bytes);
    fs::write(&b48_draft_file, &b48_bytes).unwrap();
    fs::write(
        b48_dir.join("receipt.json"),
        serde_json::to_vec_pretty(&json!({
            "schema": "violet-x46-ladder-rung-receipt-v1",
            "split": "sansio_bench48",
            "rung_id": "01-b48",
            "representation": "direct_dnf",
            "runs": { "sansio_bench48": { "path": b48_draft_file.display().to_string(), "sha256": b48_sha } }
        }))
        .unwrap(),
    )
    .unwrap();
    let b48_rep = score_x46_ladder(
        &root.join("bench48_runs"),
        X46ScoreSplit::SansioBench48,
        2500,
        &score_out,
    )
    .unwrap();
    let b48_sum = &b48_rep.rung_summaries["01-b48"];
    assert_eq!(b48_sum.total_roots, 48);
    assert_eq!(b48_sum.compiled_count, 1);
    assert_eq!(b48_sum.pure_sansio_count, 47);
    assert_eq!(b48_sum.tests_passed_count, 1);
    assert_eq!(b48_sum.joint_successes, 1);

    let _ = fs::remove_dir_all(&root);
}
