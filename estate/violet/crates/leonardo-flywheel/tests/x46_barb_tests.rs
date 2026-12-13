//! Study X-46 pre-flight tests in `leonardo-flywheel`:
//! 1. Cached Qwen2.5 BPE completion token count `<= 60` across all `H46a + unsat` forms
//! 2. `wsp/audit.rs` `W_stage1` diffing, pinned `donor_sha256`, and full/orthogonal `Q8_0` recon error
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use half::bf16;
use leonardo_flywheel::sys_metrics::{Rng64, sha256_file};
use leonardo_flywheel::wsp::audit::run_wsp_audit_stage1;
use leonardo_flywheel::wsp::operator::{SubspaceDonor, WspRecipe, run_wsp_apply};
use leonardo_lexical::surface_ir::H46aProposal;
use leonardo_lexical::x44_study::{ARCHETYPE_NAMES, ArchetypeParams, StudyDomain, build_archetype};
use safetensors::tensor::TensorView;
use safetensors::{Dtype as StDtype, serialize_to_file};
use tokenizers::Tokenizer;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("x46_fly_test_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_bf16_ckpt(dir: &Path, q_vals: &[f32], d_vals: &[f32]) -> String {
    fs::create_dir_all(dir).unwrap();
    let emb = vec![0.05f32; 16 * 64];
    let to_bf = |xs: &[f32]| -> Vec<u8> {
        let mut b = Vec::with_capacity(xs.len() * 2);
        xs.iter().for_each(|&v| b.extend_from_slice(&bf16::from_f32(v).to_le_bytes()));
        b
    };
    let bufs = [
        ("model.embed_tokens.weight", vec![16usize, 64], to_bf(&emb)),
        ("model.layers.0.self_attn.q_proj.weight", vec![64, 64], to_bf(q_vals)),
        ("model.layers.1.mlp.down_proj.weight", vec![64, 64], to_bf(d_vals)),
    ];
    let views: Vec<(String, TensorView<'_>)> = bufs
        .iter()
        .map(|(n, sh, b)| ((*n).to_string(), TensorView::new(StDtype::BF16, sh.clone(), b).unwrap()))
        .collect();
    let mut meta = HashMap::new();
    meta.insert("format".into(), "pt".into());
    serialize_to_file(views, Some(meta), &dir.join("model.safetensors")).unwrap();
    fs::write(dir.join("config.json"), r#"{"num_hidden_layers":2,"hidden_size":64}"#).unwrap();
    fs::write(dir.join("tokenizer.json"), r#"{"version":"1.0"}"#).unwrap();
    let sha = sha256_file(&dir.join("model.safetensors")).unwrap();
    fs::write(dir.join("train_receipt.json"), format!(r#"{{"merged_weights_sha256":"{sha}"}}"#)).unwrap();
    sha
}

#[test]
fn h46a_qwen25_bpe_completion_tokens_under_60() {
    let tok_paths = [
        "/data/violet/models/qwen2.5-coder-1.5b-instruct-q4_k_m/tokenizer.json",
        "/data/violet/models/qwen2.5-coder-0.5b-instruct/tokenizer.json",
    ];
    let mut checked = 0usize;
    for tp in tok_paths {
        if !Path::new(tp).exists() {
            continue;
        }
        let tok = Tokenizer::from_file(tp).expect("load cached Qwen2.5 tokenizer");
        checked += 1;
        let mut max_toks = 0usize;
        for ctrl in [H46aProposal::unsat(), H46aProposal::contradiction(), H46aProposal::abstain()] {
            let s = serde_json::to_string(&ctrl).unwrap();
            let enc = tok.encode(s, false).unwrap();
            assert!(enc.len() <= 60, "H46a control exceeded 60 tokens: {}", enc.len());
            max_toks = max_toks.max(enc.len());
        }
        for domain in StudyDomain::ALL {
            for (arch_idx, name) in ARCHETYPE_NAMES.iter().enumerate() {
                let inst = build_archetype(ArchetypeParams {
                    domain,
                    arch_idx,
                    variant: 0,
                    t0: 3,
                    t1: 42,
                    t2: 67,
                    t3: 89,
                    use_synonyms: true,
                    tag: "TOK",
                });
                let h46a = H46aProposal::from_surface_wire(&inst.wire);
                let s = serde_json::to_string(&h46a).unwrap();
                let enc = tok.encode(s.as_str(), false).unwrap();
                assert!(
                    enc.len() <= 60,
                    "H46a {} / {name} exceeded 60 BPE tokens ({}): {s}",
                    domain.frame_id(),
                    enc.len()
                );
                max_toks = max_toks.max(enc.len());
            }
        }
        assert!(max_toks > 0 && max_toks <= 60);
    }
    assert!(checked > 0, "expected at least one cached Qwen2.5 tokenizer in /data/violet/models/");
}

#[test]
fn wsp_audit_stage1_measures_orthogonal_recon_error_and_donor_pin() {
    let root = temp_dir("wsp-stage1-recon");
    let base_dir = root.join("base");
    let sft1_dir = root.join("stage1");
    let donor_dir = root.join("donor");
    let wsp_dir = root.join("wsp");

    let mut rng = Rng64::new(77);
    let base_q: Vec<f32> = (0..(64 * 64)).map(|_| rng.next_f32_uniform(0.5)).collect();
    let base_d: Vec<f32> = (0..(64 * 64)).map(|_| rng.next_f32_uniform(0.5)).collect();
    let base_sha = write_bf16_ckpt(&base_dir, &base_q, &base_d);

    let mut s1_q = base_q.clone();
    let mut s1_d = base_d.clone();
    for (i, x) in s1_q.iter_mut().enumerate() {
        *x += if i % 2 == 0 { 0.04 } else { -0.02 };
    }
    for (i, x) in s1_d.iter_mut().enumerate() {
        *x += ((i % 7) as f32 - 3.0) * 0.015;
    }
    let s1_sha = write_bf16_ckpt(&sft1_dir, &s1_q, &s1_d);

    let mut donor_d = base_d.clone();
    for i in 0..64 {
        donor_d[i * 64 + (i % 8)] += 0.2;
    }
    let donor_sha = write_bf16_ckpt(&donor_dir, &base_q, &donor_d);

    let recipe = WspRecipe {
        name: "x46-recon-test".into(),
        parent_sha256: base_sha.clone(),
        allowlist_substrings: vec!["q_proj".into(), "down_proj".into()],
        layer_scales: BTreeMap::new(),
        default_scale: 0.7,
        svd_denoise_rank: Some(4),
        q8_max_block_inflation: Some(1.05),
        subspace_donor: Some(SubspaceDonor {
            dir: donor_dir.display().to_string(),
            donor_sha256: Some(donor_sha.clone()),
            scale: 0.5,
            rank: 4,
        }),
        hypothesis: "Stage-1 diff + donor pinning + orthogonal recon error".into(),
    };
    let recipe_path = root.join("recipe.json");
    fs::write(&recipe_path, serde_json::to_vec_pretty(&recipe).unwrap()).unwrap();
    let receipt = run_wsp_apply(&base_dir, &sft1_dir, &recipe_path, &wsp_dir).expect("run_wsp_apply");
    assert_eq!(receipt.donor_weights_sha256.as_deref(), Some(donor_sha.as_str()));

    let base_uqff = root.join("base.uqff");
    let wsp_uqff = root.join("wsp.uqff");
    fs::write(&base_uqff, b"base-uqff-v1").unwrap();
    fs::write(&wsp_uqff, b"wsp-uqff-v1-edited").unwrap();
    let audit_json = root.join("audit.json");

    let audit = run_wsp_audit_stage1(
        &base_dir,
        Some(&sft1_dir),
        &wsp_dir,
        &base_uqff,
        &wsp_uqff,
        Some(&donor_sha),
        1.10,
        0.30,
        &audit_json,
    )
    .expect("run_wsp_audit_stage1");
    assert_eq!(audit.schema, "violet-x46-wsi-audit-v2");
    assert!(audit.passed, "audit failed: {:?}", audit.reasons);
    assert_eq!(audit.base_weights_sha256, base_sha);
    assert_eq!(audit.stage1_weights_sha256, s1_sha);
    assert!(audit.full_reconstruction_error > 0.0);
    assert!(audit.orthogonal_reconstruction_error >= 0.0);
    assert!(audit.delta_orthogonal_error >= 0.0);
    assert_eq!(audit.donor_weights_sha256.as_deref(), Some(donor_sha.as_str()));

    let mismatch = run_wsp_audit_stage1(
        &base_dir,
        Some(&sft1_dir),
        &wsp_dir,
        &base_uqff,
        &wsp_uqff,
        Some("0000000000000000000000000000000000000000000000000000000000000000"),
        1.10,
        0.30,
        &root.join("audit_mismatch.json"),
    )
    .expect("audit mismatch returns fail-closed report");
    assert!(!mismatch.passed, "expected donor_sha256 mismatch to fail closed");
    assert!(mismatch.reasons.iter().any(|r| r.contains("donor_sha256 mismatch")));
    let _ = fs::remove_dir_all(&root);
}
