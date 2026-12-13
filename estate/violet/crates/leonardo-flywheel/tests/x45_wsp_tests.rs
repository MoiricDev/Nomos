//! Integration tests for Pure-Rust Study X-45 Weight-Space Programming (`wsp/`)
//! and `runner_x45` 7-stage slot, prompt, and nomination custody contracts.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use half::{bf16, f16};
use leonardo_flywheel::runner_x45::{
    StudyStage, load_x45_confirm_nomination, parse_and_validate_x45_prompts, parse_x45_study_slot,
};
use leonardo_flywheel::sys_metrics::{Rng64, sha256_file};
use leonardo_flywheel::wsp::audit::{run_wsp_audit, run_wsp_audit_stage1};
use leonardo_flywheel::wsp::operator::{SubspaceDonor, WspRecipe, run_wsp_apply};
use leonardo_flywheel::wsp::profile::run_wsp_profile;
use leonardo_lexical::benchmark::Split;
use safetensors::tensor::TensorView;
use safetensors::{Dtype as StDtype, serialize_to_file};
use serde_json::json;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("x45_wsp_test_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_st_checkpoint(
    dir: &Path,
    tensors: Vec<(&str, StDtype, Vec<usize>, Vec<f32>)>,
) {
    fs::create_dir_all(dir).unwrap();
    let mut raw_bufs: Vec<(String, StDtype, Vec<usize>, Vec<u8>)> = Vec::new();
    for (name, dt, shape, vals) in tensors {
        let mut bytes = Vec::new();
        match dt {
            StDtype::BF16 => vals.iter().for_each(|&v| bytes.extend_from_slice(&bf16::from_f32(v).to_le_bytes())),
            StDtype::F16 => vals.iter().for_each(|&v| bytes.extend_from_slice(&f16::from_f32(v).to_le_bytes())),
            StDtype::F32 => vals.iter().for_each(|&v| bytes.extend_from_slice(&v.to_le_bytes())),
            _ => panic!("unsupported test dtype"),
        }
        raw_bufs.push((name.to_string(), dt, shape, bytes));
    }
    let views: Vec<(String, TensorView<'_>)> = raw_bufs
        .iter()
        .map(|(n, dt, sh, b)| (n.clone(), TensorView::new(*dt, sh.clone(), b).unwrap()))
        .collect();
    let mut meta = HashMap::new();
    meta.insert("format".into(), "pt".into());
    serialize_to_file(views, Some(meta), &dir.join("model.safetensors")).unwrap();
    fs::write(dir.join("config.json"), r#"{"num_hidden_layers":2,"hidden_size":64}"#).unwrap();
    fs::write(dir.join("tokenizer.json"), r#"{"version":"1.0"}"#).unwrap();
    let sha = sha256_file(&dir.join("model.safetensors")).unwrap();
    fs::write(dir.join("train_receipt.json"), format!(r#"{{"merged_weights_sha256":"{sha}"}}"#)).unwrap();
}

#[test]
fn wsp_profile_supports_mixed_dtypes_and_reports_svd_and_inflation() {
    let root = temp_dir("profile");
    let base_dir = root.join("base");
    let tuned_dir = root.join("tuned");
    let mut rng = Rng64::new(11);
    let base_q: Vec<f32> = (0..(64 * 64)).map(|_| rng.next_f32_uniform(0.4)).collect();
    let mut base_d: Vec<f32> = vec![0.25; 64 * 64];
    for i in (0..(64 * 64)).step_by(32) {
        base_d[i] = 0.5;
    }
    let emb = vec![0.1f32; 16 * 64];
    write_st_checkpoint(&base_dir, vec![
        ("model.embed_tokens.weight", StDtype::BF16, vec![16, 64], emb.clone()),
        ("model.layers.0.self_attn.q_proj.weight", StDtype::BF16, vec![64, 64], base_q.clone()),
        ("model.layers.1.mlp.down_proj.weight", StDtype::F16, vec![64, 64], base_d.clone()),
    ]);

    let mut tuned_q = base_q;
    for r in 0..64 {
        for c in 0..64 {
            let s1 = 0.08 * ((r as f32 * 0.1).sin()) * ((c as f32 * 0.15).cos());
            let s2 = 0.04 * ((r as f32 * 0.25).cos()) * ((c as f32 * 0.05).sin());
            tuned_q[r * 64 + c] += s1 + s2;
        }
    }
    let mut tuned_d = base_d;
    tuned_d[0] = 1.40; // 2.8x inflation over 0.50 block max
    write_st_checkpoint(&tuned_dir, vec![
        ("model.embed_tokens.weight", StDtype::BF16, vec![16, 64], emb),
        ("model.layers.0.self_attn.q_proj.weight", StDtype::F32, vec![64, 64], tuned_q),
        ("model.layers.1.mlp.down_proj.weight", StDtype::BF16, vec![64, 64], tuned_d),
    ]);

    let out_json = root.join("profile.json");
    let rpt = run_wsp_profile(&base_dir, &tuned_dir, &out_json).unwrap();
    assert_eq!(rpt.linear_tensor_count, 2);
    assert!(rpt.inflated_blocks >= 1);
    assert!(rpt.max_block_inflation > 2.5);
    assert_eq!(rpt.worst_inflated_tensors[0].layer_idx, 1);
    let q_sum = rpt.top_sv_tensors.iter().find(|t| t.layer_idx == 0).unwrap();
    assert!(q_sum.top_svs[0] > q_sum.top_svs[1] && q_sum.top_svs[1] > 0.1);
    assert!(q_sum.effective_spectral_rank >= 1.2 && q_sum.effective_spectral_rank <= 2.5);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn wsp_apply_q8_block_clamp_caps_outlier_and_preserves_retention() {
    let root = temp_dir("clamp");
    let base_dir = root.join("base");
    let tuned_dir = root.join("tuned");
    let wsp_dir = root.join("wsp");

    let mut base_d = vec![0.0f32; 32 * 64];
    for blk in base_d.chunks_mut(32) {
        blk[0] = 0.50;
        for (i, v) in blk.iter_mut().enumerate().skip(1) {
            *v = ((i as f32) - 16.0) * 0.02;
        }
    }
    let base_q = vec![0.3f32; 32 * 64];
    write_st_checkpoint(&base_dir, vec![
        ("model.layers.0.self_attn.q_proj.weight", StDtype::BF16, vec![32, 64], base_q.clone()),
        ("model.layers.0.mlp.down_proj.weight", StDtype::BF16, vec![32, 64], base_d.clone()),
    ]);

    let mut tuned_d = base_d.clone();
    tuned_d[0] = 1.35; // > 2.6x inflation spike on block 0 elem 0
    for v in &mut tuned_d[1..32] {
        *v += 0.04; // sibling positive signal that must remain unpoisoned
    }
    for v in &mut tuned_d[32..64] {
        *v += 0.05;
    }
    let tuned_q: Vec<f32> = base_q.iter().map(|v| v + 0.5).collect(); // non-allowlisted
    write_st_checkpoint(&tuned_dir, vec![
        ("model.layers.0.self_attn.q_proj.weight", StDtype::BF16, vec![32, 64], tuned_q),
        ("model.layers.0.mlp.down_proj.weight", StDtype::BF16, vec![32, 64], tuned_d),
    ]);

    let pre = run_wsp_profile(&base_dir, &tuned_dir, &root.join("pre.json")).unwrap();
    assert!(pre.max_block_inflation > 2.0);

    let recipe = WspRecipe {
        name: "clamp_test".into(),
        parent_sha256: sha256_file(&base_dir.join("model.safetensors")).unwrap(),
        allowlist_substrings: vec!["mlp.down_proj".into()],
        layer_scales: BTreeMap::from([(0, 1.0)]),
        default_scale: 1.0,
        svd_denoise_rank: None,
        q8_max_block_inflation: Some(1.05),
        subspace_donor: None,
        hypothesis: "cap block inflation <= 1.05x".into(),
    };
    let recipe_path = root.join("recipe.json");
    fs::write(&recipe_path, serde_json::to_string_pretty(&recipe).unwrap()).unwrap();

    let rcpt = run_wsp_apply(&base_dir, &tuned_dir, &recipe_path, &wsp_dir).unwrap();
    assert!(rcpt.touched_blocks > 0 && rcpt.changed_q8_blocks > 0);
    assert!(rcpt.max_block_inflation <= 1.05, "got {}", rcpt.max_block_inflation);
    assert!(rcpt.q8_signal_retention > 0.70, "got {}", rcpt.q8_signal_retention);

    let post = run_wsp_profile(&base_dir, &wsp_dir, &root.join("post.json")).unwrap();
    assert_eq!(post.inflated_blocks, 0);
    assert!(post.max_block_inflation <= 1.05);
    assert!(post.q8_signal_retention > 0.70);
    let q_summary = post.top_sv_tensors.iter().find(|t| t.projection == "self_attn.q_proj.weight").unwrap();
    assert_eq!(q_summary.delta_frob, 0.0, "non-allowlisted q_proj must stay untouched");

    // Audit pass + fail verification
    let uqff_a = root.join("base.uqff");
    let uqff_b = root.join("wsp.uqff");
    fs::write(&uqff_a, b"uqff-base-bytes").unwrap();
    fs::write(&uqff_b, b"uqff-wsp-bytes").unwrap();

    let pass_rpt = run_wsp_audit(
        &base_dir, &wsp_dir, &uqff_a, &uqff_b, 1.05, 0.50, &root.join("audit_pass.json"),
    ).unwrap();
    assert!(pass_rpt.passed, "expected audit pass, got {:?}", pass_rpt.reasons);

    let fail_same_uqff = run_wsp_audit(
        &base_dir, &wsp_dir, &uqff_a, &uqff_a, 1.05, 0.50, &root.join("audit_same_uqff.json"),
    ).unwrap();
    assert!(!fail_same_uqff.passed);

    let fail_ret = run_wsp_audit(
        &base_dir, &wsp_dir, &uqff_a, &uqff_b, 1.05, 1.50, &root.join("audit_ret.json"),
    ).unwrap();
    assert!(!fail_ret.passed);

    fs::write(wsp_dir.join("wsp_receipt.json"), "{bad json").unwrap();
    let fail_rcpt = run_wsp_audit(
        &base_dir, &wsp_dir, &uqff_a, &uqff_b, 1.05, 0.50, &root.join("audit_bad_rcpt.json"),
    ).unwrap();
    assert!(!fail_rcpt.passed && !fail_rcpt.receipt_valid);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn wsp_apply_svd_denoise_rank_and_donor_suppress_isotropic_noise() {
    let root = temp_dir("svd_denoise");
    let (base_dir, tuned_dir, donor_dir, wsp_dir) = (
        root.join("base"), root.join("tuned"), root.join("donor"), root.join("wsp"),
    );
    let base_w = vec![0.25f32; 64 * 64];
    let mut rng = Rng64::new(77);
    let mut tuned_w = base_w.clone();
    let mut donor_w = base_w.clone();
    for r in 0..64 {
        for c in 0..64 {
            let sig = 0.08 * ((r as f32 * 0.2).sin()) * ((c as f32 * 0.1).cos())
                + 0.04 * ((r as f32 * 0.07).cos()) * ((c as f32 * 0.3).sin());
            let noise = rng.next_f32_uniform(0.05);
            tuned_w[r * 64 + c] += sig + noise;
            donor_w[r * 64 + c] += 0.04 * ((r as f32 * 0.12).sin()) * ((c as f32 * 0.18).cos());
        }
    }
    write_st_checkpoint(&base_dir, vec![("model.layers.0.self_attn.o_proj.weight", StDtype::BF16, vec![64, 64], base_w)]);
    write_st_checkpoint(&tuned_dir, vec![("model.layers.0.self_attn.o_proj.weight", StDtype::BF16, vec![64, 64], tuned_w)]);
    write_st_checkpoint(&donor_dir, vec![("model.layers.0.self_attn.o_proj.weight", StDtype::BF16, vec![64, 64], donor_w)]);

    let pre = run_wsp_profile(&base_dir, &tuned_dir, &root.join("pre.json")).unwrap();
    let donor_sha = sha256_file(&donor_dir.join("model.safetensors")).unwrap();
    let recipe = WspRecipe {
        name: "svd_r2".into(),
        parent_sha256: sha256_file(&base_dir.join("model.safetensors")).unwrap(),
        allowlist_substrings: vec!["o_proj".into()],
        layer_scales: BTreeMap::new(),
        default_scale: 1.0,
        svd_denoise_rank: Some(2),
        q8_max_block_inflation: Some(1.50),
        subspace_donor: Some(SubspaceDonor {
            dir: donor_dir.display().to_string(),
            donor_sha256: Some(donor_sha.clone()),
            scale: 0.5,
            rank: 1,
        }),
        hypothesis: "rank-2 subspace denoising".into(),
    };
    let rpath = root.join("recipe.json");
    fs::write(&rpath, serde_json::to_string_pretty(&recipe).unwrap()).unwrap();
    let rcpt = run_wsp_apply(&base_dir, &tuned_dir, &rpath, &wsp_dir).unwrap();
    assert_eq!(rcpt.donor_weights_sha256.as_deref(), Some(donor_sha.as_str()));
    let post = run_wsp_profile(&base_dir, &wsp_dir, &root.join("post.json")).unwrap();

    assert!(pre.top_sv_tensors[0].residual_energy_ratio > 0.10);
    assert!(post.top_sv_tensors[0].residual_energy_ratio < 0.02);
    assert!(post.top_sv_tensors[0].effective_spectral_rank <= 2.3);

    // Stage-1 audit + donor SHA-256 mismatch rejection + full & orthogonal error reporting
    let (uqff_a, uqff_b) = (root.join("s1.uqff"), root.join("wsp.uqff"));
    fs::write(&uqff_a, b"s1").unwrap();
    fs::write(&uqff_b, b"wsp").unwrap();
    let ok_s1 = run_wsp_audit_stage1(
        &base_dir, Some(&tuned_dir), &wsp_dir, &uqff_a, &uqff_b,
        Some(&donor_sha), 1.50, 0.50, &root.join("s1_pass.json"),
    ).unwrap();
    assert!(ok_s1.passed, "expected stage1 audit pass: {:?}", ok_s1.reasons);
    assert!(ok_s1.full_reconstruction_error > 0.0);
    assert!(ok_s1.orthogonal_reconstruction_error >= 0.0);
    let bad_donor = run_wsp_audit_stage1(
        &base_dir, Some(&tuned_dir), &wsp_dir, &uqff_a, &uqff_b,
        Some(&"0".repeat(64)), 1.50, 0.50, &root.join("s1_bad_donor.json"),
    ).unwrap();
    assert!(!bad_donor.passed && !bad_donor.receipt_valid);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn runner_x45_parses_all_7_stages_prompts_and_nomination() {
    let cases = [
        ("x45-study-trainfit-arm1", StudyStage::TrainFit, "arm1", Split::Train, false, false),
        ("x45-study-trainholdout-arm1", StudyStage::TrainHoldout, "arm1", Split::Train, false, false),
        ("x45-study-calib-arm.2", StudyStage::Calib, "arm.2", Split::Train, false, false),
        ("x45-study-confirm256-arm_3", StudyStage::Confirm256, "arm_3", Split::Confirm, true, false),
        ("x45-study-legacy-confirm-x45-sft1", StudyStage::LegacyConfirm, "x45-sft1", Split::Confirm, true, false),
        ("x45-study-sansio-train-arm1", StudyStage::SansIoTrain, "arm1", Split::Train, false, true),
        ("x45-study-sansio-holdout-arm1", StudyStage::SansIoHoldout, "arm1", Split::Confirm, true, true),
    ];
    for (slot, st, arm, split, nom, free) in cases {
        assert_eq!(parse_x45_study_slot(slot).unwrap(), (st, arm));
        assert_eq!(st.expected_split(), split);
        assert_eq!(st.requires_nomination(), nom);
        assert_eq!(st.is_free_form(), free);
        assert!(!st.prompt_plan("compact_sir").is_empty());
    }
    assert!(parse_x45_study_slot("x45-study-calib-").is_err());
    assert!(parse_x45_study_slot("x44-study-calib-arm1").is_err());
    assert!(parse_x45_study_slot("x45-study-calib-bad/arm").is_err());

    let compact_doc = json!({
        "schema": "violet-x45-study-prompts-v1", "split": "train", "subset": "trainfit",
        "representation": "compact_sir", "retriever": "hybrid",
        "cir_json_schema": {"type": "object"},
        "system_prompts": {"thermal_interlock_v1": "SYS"},
        "schemas": {"thermal_interlock_v1": {"type": "object"}},
        "cases": [{"cluster_id": "x45-tf-000", "domain": "thermal_interlock_v1", "user_prompt": "U"}]
    });
    let raw_c = serde_json::to_vec(&compact_doc).unwrap();
    let d1 = parse_and_validate_x45_prompts(&raw_c, StudyStage::TrainFit, "compact_sir", "trainfit_hybrid_compact_sir").unwrap();
    assert_eq!(d1.case_count(), 1);
    assert!(parse_and_validate_x45_prompts(&raw_c, StudyStage::Confirm256, "compact_sir", "k").is_err());

    let sansio_doc = json!({
        "schema": "violet-x45-study-prompts-v1", "split": "confirm", "subset": "sansio_holdout",
        "representation": "shared", "retriever": "none",
        "cir_json_schema": {"type": "object"},
        "system_prompts": {"rust_sansio_v1": "SYS"},
        "schemas": {},
        "cases": [{"cluster_id": "sansio-ho-00", "domain": "rust_sansio_v1", "user_prompt": "U"}]
    });
    let d2 = parse_and_validate_x45_prompts(&serde_json::to_vec(&sansio_doc).unwrap(), StudyStage::SansIoHoldout, "direct_dnf", "sansio_holdout").unwrap();
    assert_eq!(d2.case_count(), 1);

    let root = temp_dir("nom");
    let nom_path = root.join("x45_confirm_nomination.json");
    assert!(load_x45_confirm_nomination(&nom_path).is_err());
    fs::write(&nom_path, r#"{"nominated_arm":"a","nominated_retriever":"bad","calib_report_sha256":"x"}"#).unwrap();
    assert!(load_x45_confirm_nomination(&nom_path).is_err());
    let ok_sha = "a".repeat(64);
    fs::write(&nom_path, format!(r#"{{"nominated_arm":"x45-compact","nominated_retriever":"hybrid","calib_report_sha256":"{ok_sha}"}}"#)).unwrap();
    let (nom, sha) = load_x45_confirm_nomination(&nom_path).unwrap();
    assert_eq!(nom.nominated_arm, "x45-compact");
    assert_eq!(sha.len(), 64);
    let _ = fs::remove_dir_all(&root);
}
