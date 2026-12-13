//! CLI subcommand implementations for `leonardo-lexical`.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use leonardo_verify::z3_adapter::Z3Adapter;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use leonardo_lexical::admission::{AdmissionMode, FrozenAdmission, admit_draft};
use leonardo_lexical::b0_lexical::{FrozenDraft, run_b0_case};
use leonardo_lexical::benchmark::{
    PublicPromptCase, Split, generate_split, system_prompt, user_prompt,
};
use leonardo_lexical::cir::cir_json_schema;
use leonardo_lexical::eval::{ArmEvaluation, paired_compare, score_frozen_admissions};
use leonardo_lexical::grammar_parity::{TokenizerParityReport, verify_tokenizer_parity};

#[derive(Serialize, Deserialize)]
struct ExportedPrompts {
    schema: String,
    split: Split,
    count: usize,
    system_prompt: String,
    cir_json_schema: serde_json::Value,
    cases: Vec<ExportedCase>,
}

#[derive(Serialize, Deserialize)]
struct ExportedCase {
    #[serde(flatten)]
    public: PublicPromptCase,
    user_prompt: String,
}

#[derive(Serialize, Deserialize)]
struct FrozenDraftFile {
    schema: String,
    split: Split,
    model_id: String,
    decoding_mode: String,
    drafts: Vec<FrozenDraft>,
}

#[derive(Serialize, Deserialize)]
struct FrozenAdmissionFile {
    schema: String,
    split: Split,
    drafts_sha256: String,
    admission_mode: AdmissionMode,
    admissions: Vec<FrozenAdmission>,
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

pub fn cmd_export_prompts(split: Split, out: PathBuf) -> Result<()> {
    let clusters = generate_split(split);
    let cases: Vec<ExportedCase> = clusters
        .iter()
        .map(|c| {
            let pub_c = c.to_public();
            let up = user_prompt(&pub_c);
            ExportedCase {
                public: pub_c,
                user_prompt: up,
            }
        })
        .collect();
    let payload = ExportedPrompts {
        schema: "violet-x35-public-prompts-v1".into(),
        split,
        count: cases.len(),
        system_prompt: system_prompt().into(),
        cir_json_schema: cir_json_schema(),
        cases,
    };
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    let raw = serde_json::to_vec_pretty(&payload)?;
    let digest = sha256_bytes(&raw);
    fs::write(&out, &raw)?;
    println!(
        "exported {} public {} prompts -> {} (sha256={})",
        payload.count,
        split.as_str(),
        out.display(),
        digest
    );
    Ok(())
}

pub fn cmd_verify_parity(manifests_dir: PathBuf, out: PathBuf) -> Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(&manifests_dir)
        .with_context(|| format!("reading {}", manifests_dir.display()))?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    entries.sort();
    let mut reports: Vec<TokenizerParityReport> = Vec::new();
    for path in entries {
        let val: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
        let model_id = val["id"].as_str().unwrap_or("unknown");
        let arch = val["architecture"].as_str().unwrap_or("");
        let local_dir = val["local_dir"].as_str().unwrap_or("");
        let tok_file = val["tokenizer"]["file"].as_str().unwrap_or("");
        let tok_fam = val["tokenizer"]["family"].as_str().unwrap_or("");
        let tok_path = PathBuf::from(local_dir).join(tok_file);
        let is_rwkv = arch == "rwkv7";
        let rep = verify_tokenizer_parity(model_id, tok_fam, &tok_path, is_rwkv)?;
        println!(
            "parity {:35} vocab={:6} valid={}/{} invalid_rej={}/{} det={} rt={} PASS={}",
            rep.model_id,
            rep.vocab_size,
            rep.valid_probes_accepted,
            rep.valid_probes_tested,
            rep.invalid_probes_rejected,
            rep.invalid_probes_tested,
            rep.mask_determinism_passed,
            rep.byte_roundtrip_passed,
            rep.parity_passed
        );
        if !rep.parity_passed {
            bail!("tokenizer parity failed for {}", rep.model_id);
        }
        reports.push(rep);
    }
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&out, serde_json::to_vec_pretty(&reports)?)?;
    println!(
        "all {} model tokenizer parity checks PASSED -> {}",
        reports.len(),
        out.display()
    );
    Ok(())
}

pub fn cmd_run_b0(split: Split, out: PathBuf) -> Result<()> {
    let clusters = generate_split(split);
    let drafts: Vec<FrozenDraft> = clusters
        .iter()
        .map(|c| run_b0_case(&c.to_public()))
        .collect();
    let payload = FrozenDraftFile {
        schema: "violet-x35-frozen-drafts-v1".into(),
        split,
        model_id: "B0-lexical".into(),
        decoding_mode: "deterministic".into(),
        drafts,
    };
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    let raw = serde_json::to_vec_pretty(&payload)?;
    fs::write(&out, &raw)?;
    println!(
        "B0-lexical {} drafts frozen -> {} (sha256={})",
        split.as_str(),
        out.display(),
        sha256_bytes(&raw)
    );
    Ok(())
}

pub fn cmd_admit_and_score(
    split: Split,
    drafts: PathBuf,
    mode: AdmissionMode,
    deadline_ms: u64,
    out_admissions: PathBuf,
    out_eval: PathBuf,
) -> Result<()> {
    let raw_drafts =
        fs::read(&drafts).with_context(|| format!("reading drafts {}", drafts.display()))?;
    let drafts_sha = sha256_bytes(&raw_drafts);
    let draft_file: FrozenDraftFile = serde_json::from_slice(&raw_drafts)?;
    if draft_file.split != split {
        bail!(
            "split mismatch: expected {:?}, drafts have {:?}",
            split,
            draft_file.split
        );
    }
    let clusters = generate_split(split);
    let z3 = Z3Adapter::default();

    let admissions: Vec<FrozenAdmission> = clusters
        .iter()
        .zip(draft_file.drafts.iter())
        .map(|(c, d)| admit_draft(&c.to_public(), d, mode, &z3))
        .collect();

    let adm_file = FrozenAdmissionFile {
        schema: "violet-x35-frozen-admissions-v1".into(),
        split,
        drafts_sha256: drafts_sha,
        admission_mode: mode,
        admissions: admissions.clone(),
    };
    if let Some(parent) = out_admissions.parent() {
        fs::create_dir_all(parent)?;
    }
    let adm_raw = serde_json::to_vec_pretty(&adm_file)?;
    fs::write(&out_admissions, &adm_raw)?;

    let eval = score_frozen_admissions(&clusters, &admissions, deadline_ms, &z3);
    if let Some(parent) = out_eval.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&out_eval, serde_json::to_vec_pretty(&eval)?)?;
    println!(
        "[{}:{}] {} | {} | {} => syntax={:.4} sem_acc={:.4} valid_cov={:.4} overall={:.4} wrong={}/{} ({:.4}) neg_rej={}/{} ambig_abs={}/{} p95={:.1}ms",
        split.as_str(),
        deadline_ms,
        eval.model_id,
        eval.decoding_mode,
        eval.admission_mode.as_str(),
        eval.syntax_validity,
        eval.source_supported_semantic_accuracy,
        eval.valid_coverage,
        eval.overall_verified_rate,
        eval.wrong_admissions,
        eval.total_clusters,
        eval.wrong_admission_rate,
        eval.neg_control_rejections,
        eval.neg_control_clusters,
        eval.ambiguity_abstentions,
        eval.ambiguous_clusters,
        eval.p95_latency_ms
    );
    Ok(())
}

pub fn cmd_compare(challenger: PathBuf, baseline: PathBuf, out: Option<PathBuf>) -> Result<()> {
    let c_eval: ArmEvaluation = serde_json::from_str(&fs::read_to_string(&challenger)?)?;
    let b_eval: ArmEvaluation = serde_json::from_str(&fs::read_to_string(&baseline)?)?;
    let c_all: Vec<f64> = c_eval
        .per_cluster
        .iter()
        .map(|x| if x.verified_success { 1.0 } else { 0.0 })
        .collect();
    let b_all: Vec<f64> = b_eval
        .per_cluster
        .iter()
        .map(|x| if x.verified_success { 1.0 } else { 0.0 })
        .collect();
    let c_g: Vec<f64> = c_eval
        .per_cluster
        .iter()
        .filter(|x| x.stratum.is_groundable())
        .map(|x| if x.valid_correct_admission { 1.0 } else { 0.0 })
        .collect();
    let b_g: Vec<f64> = b_eval
        .per_cluster
        .iter()
        .filter(|x| x.stratum.is_groundable())
        .map(|x| if x.valid_correct_admission { 1.0 } else { 0.0 })
        .collect();

    let cname = format!(
        "{}+{}+{}",
        c_eval.model_id,
        c_eval.decoding_mode,
        c_eval.admission_mode.as_str()
    );
    let bname = format!(
        "{}+{}+{}",
        b_eval.model_id,
        b_eval.decoding_mode,
        b_eval.admission_mode.as_str()
    );
    let cmp_all = paired_compare(&cname, &bname, "overall_verified_rate", &c_all, &b_all);
    let cmp_g = paired_compare(&cname, &bname, "groundable_valid_coverage", &c_g, &b_g);
    let bundle = serde_json::json!({
        "overall_verified_rate": cmp_all,
        "groundable_valid_coverage": cmp_g,
    });
    println!("{}", serde_json::to_string_pretty(&bundle)?);
    if let Some(p) = out {
        fs::write(p, serde_json::to_vec_pretty(&bundle)?)?;
    }
    Ok(())
}
