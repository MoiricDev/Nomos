//! Tests for Study X-47 Monte Carlo FWER calibration, native `B0-B6` / `BarbBurnNative`
//! CLI arg forwarding, `P1` Holm McNemar, and `P3` non-inferiority curve logic (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use leonardo_flywheel::eval_ladder::{
    EvalLadderManifest, LadderPromptAsset, LadderRungSpec, run_eval_ladder,
};
use leonardo_flywheel::eval_ladder_backends::LadderBackend;
use leonardo_flywheel::eval_ladder_score::{X46ScoreSplit, score_x46_ladder};
use leonardo_flywheel::sys_metrics::sha256_bytes;
use leonardo_flywheel::x47_eval_types::{apply_holm_bonferroni, paired_contrast};
use leonardo_flywheel::x47_gate_sim::run_gate_simulation;
use leonardo_lexical::benchmark::Split;
use leonardo_lexical::surface_ir::H46aProposal;
use leonardo_lexical::x44_study::StudyDomain;
use leonardo_lexical::x44_study::export::{X44StudyPromptCase, X44StudyPromptsDoc};
use leonardo_lexical::x44_study::worlds::{default_authority_policy, generate_calib32_worlds};
use leonardo_lexical::x45_study::X45Representation;
use leonardo_lexical::x45_study::packet_norm::retrieve_and_normalize_world;
use leonardo_lexical::x46_barb::X46EvalRepr;
use serde_json::json;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("violet-x47-gates-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn gate_simulation_proves_naive_fails_and_calibrates_fwer_le_5pct() {
    let rec = run_gate_simulation(20_000, None).unwrap();
    assert!(rec.naive_single_monitor_2root_fwer > 0.90);
    assert!(rec.calibrated_dual_monitor_roots >= 4);
    assert!(rec.calibrated_dual_monitor_fwer_ci95_upper <= 0.05);
    assert!(rec.calibrated_p3_joint_fwer_ci95_upper <= 0.05);
    assert!(rec.calibrated_p3_delta_acc > 0.0 && rec.calibrated_p3_delta_acc <= 0.02);
    assert!(rec.calibrated_p3_delta_margin > 0.0 && rec.calibrated_p3_delta_margin <= 0.015);
}

#[test]
fn eval_ladder_forwards_v02_flags_runs_b0_and_parses_custodian1024_manifest() {
    let root = temp_dir("fwd");
    let worlds = generate_calib32_worlds();
    let policy = default_authority_policy();
    let mut cases = Vec::new();
    let mut mock_drafts = Vec::new();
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
        let prop = H46aProposal::from_descriptor_proposal(&w.gold_direct_dnf);
        mock_drafts.push(json!({
            "cluster_id": w.cluster_id,
            "raw_output": serde_json::to_string(&prop).unwrap(),
            "latency_ms": 5.0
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
    let pdoc = X44StudyPromptsDoc {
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
    let prompts_path = root.join("prompts.json");
    let p_bytes = serde_json::to_vec_pretty(&pdoc).unwrap();
    let p_sha = sha256_bytes(&p_bytes);
    fs::write(&prompts_path, &p_bytes).unwrap();

    let args_log = root.join("argv.log");
    let mock_json = root.join("mock_out.json");
    fs::write(
        &mock_json,
        serde_json::to_vec(&json!({"drafts": mock_drafts})).unwrap(),
    )
    .unwrap();
    let bin = root.join("mock-v02.sh");
    fs::write(
        &bin,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" > '{}'\nout=''\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--out\" ]; then out=\"$2\"; shift 2; else shift; fi\ndone\ncp '{}' \"$out\"\n",
            args_log.display(),
            mock_json.display()
        ),
    )
    .unwrap();
    let mut perms = fs::metadata(&bin).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&bin, perms).unwrap();

    let man = EvalLadderManifest {
        schema: "violet-x47-eval-ladder-manifest-v1".into(),
        split: X46ScoreSplit::Calib,
        requires_nomination: false,
        nomination_path: None,
        prompts: BTreeMap::from([(
            "calib_h46a".into(),
            LadderPromptAsset {
                path: prompts_path.display().to_string(),
                sha256: p_sha,
                representation: "h46a".into(),
            },
        )]),
        rungs: vec![
            LadderRungSpec {
                rung_id: "01-b0".into(),
                arm_id: "b0-lexical".into(),
                prompt_key: "calib_h46a".into(),
                vram_cap_bytes: None,
                backend: LadderBackend::B0Lexical {},
            },
            LadderRungSpec {
                rung_id: "02-v02".into(),
                arm_id: "barb-v02-real".into(),
                prompt_key: "calib_h46a".into(),
                vram_cap_bytes: None,
                backend: LadderBackend::BarbBurnNative {
                    binary: bin.display().to_string(),
                    binary_sha256: None,
                    backend_mode: "cpu".into(),
                    accelerator: "cpu".into(),
                    slab_path: None,
                    slab_sha256: None,
                    deliberation_steps: Some(8),
                    use_metron_stdio: false,
                    prefix_mode: Some("real".into()),
                    modernbert_dir: Some("/data/violet/models/modernbert-base".into()),
                    qwen_dir: Some("/data/violet/models/qwen2.5-coder-1.5b-instruct".into()),
                    checkpoint: Some("/data/tmp/ckpt".into()),
                    freeform_max_tokens: Some(384),
                    extra_args: vec![],
                },
            },
        ],
        report_run: None,
    };
    let man_p = root.join("man.json");
    let runs_dir = root.join("runs");
    fs::write(&man_p, serde_json::to_vec_pretty(&man).unwrap()).unwrap();
    let rcpt = run_eval_ladder(&man_p, &runs_dir, None, None, false).unwrap();
    assert_eq!(rcpt.rungs_executed, 2);

    let argv = fs::read_to_string(&args_log).unwrap();
    for flag in [
        "--prefix-mode real",
        "--modernbert-dir /data/violet/models/modernbert-base",
        "--qwen-dir /data/violet/models/qwen2.5-coder-1.5b-instruct",
        "--checkpoint /data/tmp/ckpt",
        "--freeform-max-tokens 384",
        "--deliberation-steps 8",
    ] {
        assert!(argv.contains(flag), "missing `{flag}` in argv: {argv}");
    }

    let rep =
        score_x46_ladder(&runs_dir, X46ScoreSplit::Calib, 2500, &root.join("scores")).unwrap();
    assert_eq!(rep.rung_summaries["01-b0"].total_roots, 32);

    // Verify Custodian1024 + MistralSafetensors schema round-trip.
    let cust_man_json = json!({
        "schema": "violet-x47-eval-ladder-manifest-v1",
        "split": "custodian1024",
        "requires_nomination": true,
        "nomination_path": null,
        "prompts": {},
        "rungs": [{
            "rung_id": "b5-qwen05b",
            "arm_id": "b5",
            "prompt_key": "cust_h46a",
            "backend": { "kind": "mistral_safetensors", "engine_bin": "/bin/true", "model_dir": "/tmp/qwen05" }
        }]
    });
    let parsed: EvalLadderManifest = serde_json::from_value(cust_man_json).unwrap();
    assert_eq!(parsed.split, X46ScoreSplit::Custodian1024);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn p1_and_p2_holm_bonferroni_mcnemar_math() {
    let mut cand = vec![true; 90];
    cand.extend(vec![false; 38]);
    let mut base1 = vec![true; 60];
    base1.extend(vec![false; 68]);
    let mut base2 = vec![true; 70];
    base2.extend(vec![false; 58]);
    let mut rows = vec![
        paired_contrast("zero", &cand, &base1),
        paired_contrast("shuffled", &cand, &base2),
    ];
    assert!(apply_holm_bonferroni(&mut rows, 0.05));
    assert!(rows.iter().all(|r| r.passed && r.holm_adjusted_p < 0.05));

    let mut tie_rows = vec![paired_contrast("tie", &cand, &cand)];
    assert!(!apply_holm_bonferroni(&mut tie_rows, 0.05));
}
