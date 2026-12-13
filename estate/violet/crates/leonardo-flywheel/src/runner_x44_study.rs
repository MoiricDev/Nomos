//! Pure-Rust Study X-44 Blade GPU slot runner (`x44-study-{calib,confirm256,legacy-confirm}-<arm>`).
//! Boots each `Q8_0` UQFF checkpoint once (`max_seqs=1, prefix_cache_n=0, kv_tokens=2048`),
//! enforces pre-confirm nomination custody, and enforces `<= 3,584 MiB` peak / `0 B` retained VRAM.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::Split;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::mistral_srv::{ChatReply, MistralServer};
use crate::runner_assets::{EngineEntry, FrozenDraftFileOut, REPO_ROOT};
use crate::sys_metrics::{current_cgroup_dir, sha256_bytes, sha256_file};
use crate::x41_manifest::BLADE_VRAM_CAP_BYTES;
use crate::x41_srv::{GenParams, chat_messages, complete_custom};

pub const X44_STUDY_RUNS: &str = "/data/violet/x44-runs";
const NOMINATION_FILE: &str = "x44_confirm_nomination.json";
const KV_TOKENS: usize = 2048;
const MAX_SEQS: usize = 1;
const PREFIX_CACHE_N: usize = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StudyStage { Calib, Confirm256, LegacyConfirm }

impl StudyStage {
    fn as_str(self) -> &'static str {
        match self { Self::Calib => "calib", Self::Confirm256 => "confirm256", Self::LegacyConfirm => "legacy_confirm" }
    }
    fn expected_split(self) -> Split {
        match self { Self::Calib => Split::Train, Self::Confirm256 | Self::LegacyConfirm => Split::Confirm }
    }
    fn requires_nomination(self) -> bool { matches!(self, Self::Confirm256 | Self::LegacyConfirm) }
    fn prompt_plan(self, rep: &str) -> Vec<(String, &'static str)> {
        match self {
            Self::Calib => vec![(format!("calib_lexical_{rep}"), "calib_lexical"), (format!("calib_hybrid_{rep}"), "calib_hybrid")],
            Self::Confirm256 => vec![(format!("confirm256_lexical_{rep}"), "confirm256_lexical"), (format!("confirm256_hybrid_{rep}"), "confirm256_hybrid")],
            Self::LegacyConfirm => vec![(format!("legacy_confirm_{rep}"), "legacy_confirm")],
        }
    }
}

#[derive(Deserialize)]
struct X44StudyCheckpointRef {
    dir: String, weights_sha256: String, train_receipt_sha256: String,
    uqff_file: String, uqff_sha256: String, representation: String,
}

#[derive(Deserialize)]
struct X44StudyGpuManifest {
    schema: String, slots: Vec<String>, binary: String, binary_sha256: String,
    prompts_paths: BTreeMap<String, String>, prompts_sha256: BTreeMap<String, String>,
    checkpoints: BTreeMap<String, X44StudyCheckpointRef>, engines: BTreeMap<String, EngineEntry>,
}

#[derive(Debug, Deserialize)]
struct X44StudyPromptCase { cluster_id: String, domain: String, user_prompt: String }

#[derive(Debug, Deserialize)]
struct X44StudyPromptsDoc {
    schema: String, split: Split, subset: String, representation: String, retriever: String,
    cir_json_schema: Value, system_prompts: BTreeMap<String, String>,
    schemas: BTreeMap<String, Value>, cases: Vec<X44StudyPromptCase>,
}

#[derive(Debug, Deserialize, Serialize)]
struct X44ConfirmNomination {
    nominated_arm: String, nominated_retriever: String, calib_report_sha256: String,
}

fn round3(v: f64) -> f64 { (v * 1000.0).round() / 1000.0 }
fn is_hex64(s: &str) -> bool { s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) }

fn parse_x44_study_slot(slot: &str) -> Result<(StudyStage, &str)> {
    let (stage, arm) = if let Some(a) = slot.strip_prefix("x44-study-calib-") { (StudyStage::Calib, a) }
        else if let Some(a) = slot.strip_prefix("x44-study-confirm256-") { (StudyStage::Confirm256, a) }
        else if let Some(a) = slot.strip_prefix("x44-study-legacy-confirm-") { (StudyStage::LegacyConfirm, a) }
        else { bail!("invalid X-44 study slot `{slot}`"); };
    if arm.is_empty() { bail!("empty arm_id in X-44 study slot `{slot}`"); }
    Ok((stage, arm))
}

fn load_confirm_nomination(path: &Path) -> Result<(X44ConfirmNomination, String)> {
    let raw = fs::read(path).with_context(|| format!("missing pre-confirm nomination gate `{}`", path.display()))?;
    let sha = sha256_bytes(&raw);
    let nom: X44ConfirmNomination = serde_json::from_slice(&raw)
        .with_context(|| format!("invalid JSON in pre-confirm nomination `{}`", path.display()))?;
    if nom.nominated_arm.is_empty()
        || (nom.nominated_retriever != "lexical" && nom.nominated_retriever != "hybrid")
        || !is_hex64(&nom.calib_report_sha256)
    {
        bail!("invalid fields in x44_confirm_nomination.json");
    }
    Ok((nom, sha))
}

fn parse_and_validate_prompts(raw: &[u8], stage: StudyStage, expected_rep: &str, key: &str) -> Result<X44StudyPromptsDoc> {
    let doc: X44StudyPromptsDoc = serde_json::from_slice(raw).with_context(|| format!("parsing `{key}`"))?;
    if doc.schema != "violet-x44-study-prompts-v1" { bail!("unexpected prompts schema `{}` for `{key}`", doc.schema); }
    if doc.split != stage.expected_split() { bail!("custody mismatch for `{key}`: {:?} != {:?}", doc.split, stage.expected_split()); }
    if doc.subset != stage.as_str() { bail!("subset mismatch for `{key}`: `{}` != `{}`", doc.subset, stage.as_str()); }
    if doc.representation != expected_rep { bail!("representation mismatch for `{key}`: `{}` != `{expected_rep}`", doc.representation); }
    if doc.retriever.is_empty() || doc.cases.is_empty() { bail!("prompts `{key}` missing retriever or 0 cases"); }
    for c in &doc.cases {
        if c.cluster_id.is_empty() { bail!("prompts `{key}` has empty cluster_id"); }
        if !doc.system_prompts.contains_key(&c.domain) { bail!("prompts `{key}` missing system_prompts[{}]", c.domain); }
        if !doc.schemas.contains_key(&c.domain) { bail!("prompts `{key}` missing schemas[{}]", c.domain); }
    }
    Ok(doc)
}

fn load_stage_prompts(
    reg: &X44StudyGpuManifest, stage: StudyStage, rep: &str,
) -> Result<Vec<(String, &'static str, String, X44StudyPromptsDoc)>> {
    let mut loaded = Vec::new();
    for (key, suffix) in stage.prompt_plan(rep) {
        let path = reg.prompts_paths.get(&key).with_context(|| format!("missing prompts_paths[{key}]"))?;
        let exp = reg.prompts_sha256.get(&key).with_context(|| format!("missing prompts_sha256[{key}]"))?;
        let raw = fs::read(path).with_context(|| format!("reading X-44 prompts `{path}`"))?;
        let sha = sha256_bytes(&raw);
        if &sha != exp { bail!("X-44 prompts `{key}` SHA-256 mismatch: {sha} != {exp}"); }
        loaded.push((key.clone(), suffix, sha, parse_and_validate_prompts(&raw, stage, rep, &key)?));
    }
    Ok(loaded)
}

fn to_draft(cid: &str, arm_id: &str, r: ChatReply) -> FrozenDraft {
    FrozenDraft {
        cluster_id: cid.to_string(), model_id: arm_id.to_string(),
        decoding_mode: "constrained".into(), raw_output: r.raw_output,
        latency_ms: round3(r.latency_ms), prompt_tokens: r.prompt_tokens,
        completion_tokens: r.completion_tokens, error: r.error, ticks: None,
    }
}

fn run_prompt_doc(
    srv: &mut MistralServer, arm_id: &str, suffix: &str, doc: &X44StudyPromptsDoc, out_dir: &Path,
) -> Result<(String, String, Value, usize)> {
    let mut drafts = Vec::with_capacity(doc.cases.len());
    for case in &doc.cases {
        let params = GenParams {
            temperature: 0.0, top_p: None, seed: 42, max_tokens: 220,
            schema: Some(("x44_proposal", &doc.schemas[&case.domain])), timeout_secs: 45,
        };
        let msgs = chat_messages(&doc.system_prompts[&case.domain], &case.user_prompt);
        drafts.push(to_draft(&case.cluster_id, arm_id, complete_custom(srv, &msgs, &params)));
    }
    let count = drafts.len();
    let errors = drafts.iter().filter(|d| d.error.is_some()).count();
    let mean_lat = drafts.iter().map(|d| d.latency_ms).sum::<f64>() / (count.max(1) as f64);
    let fname = format!("drafts_{arm_id}_{suffix}.json");
    let out_doc = FrozenDraftFileOut {
        schema: "violet-x44-study-frozen-drafts-v1".into(), split: doc.split,
        model_id: arm_id.to_string(), decoding_mode: "constrained".into(), k_ticks: 1, drafts,
    };
    let out_file = out_dir.join(&fname);
    let raw = (serde_json::to_string_pretty(&out_doc)? + "\n").into_bytes();
    let sha = sha256_bytes(&raw);
    fs::write(&out_file, &raw)?;
    Ok((fname, sha.clone(), json!({
        "path": out_file.display().to_string(), "sha256": sha, "retriever": doc.retriever,
        "count": count, "errors": errors, "mean_latency_ms": round3(mean_lat),
    }), errors))
}

pub fn run_x44_study_slot(slot: &str, out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)?;
    let (stage, arm_id) = parse_x44_study_slot(slot)?;
    let nomination = if stage.requires_nomination() {
        Some(load_confirm_nomination(&Path::new(X44_STUDY_RUNS).join(NOMINATION_FILE))?)
    } else { None };
    let reg: X44StudyGpuManifest = serde_json::from_str(
        &fs::read_to_string(Path::new(REPO_ROOT).join("experiments/X-44/study_gpu.json"))?,
    )?;
    if reg.schema != "violet-x44-study-rust-gpu-v1" || !reg.slots.iter().any(|s| s == slot)
        || reg.binary.is_empty() || !is_hex64(&reg.binary_sha256)
    {
        bail!("unsupported X-44 study slot `{slot}` or invalid experiments/X-44/study_gpu.json");
    }
    let ckpt = reg.checkpoints.get(arm_id).with_context(|| format!("missing checkpoints[{arm_id}]"))?;
    if ckpt.representation != "direct_dnf" && ckpt.representation != "surface_ir" {
        bail!("invalid checkpoint representation `{}` for {arm_id}", ckpt.representation);
    }
    let w_sha = sha256_file(&PathBuf::from(&ckpt.dir).join("model.safetensors"))?;
    if w_sha != ckpt.weights_sha256 { bail!("weights SHA-256 mismatch for {arm_id}"); }
    let tr_sha = sha256_file(&PathBuf::from(&ckpt.dir).join("train_receipt.json"))?;
    if tr_sha != ckpt.train_receipt_sha256 { bail!("train_receipt SHA-256 mismatch for {arm_id}"); }
    let uqff_path = PathBuf::from(&ckpt.uqff_file);
    let uqff_sha = sha256_file(&uqff_path)?;
    if uqff_sha != ckpt.uqff_sha256 { bail!("UQFF SHA-256 mismatch for {arm_id}"); }
    let eng = reg.engines.get("mistralrs-v0.9.5").context("missing mistralrs-v0.9.5")?;
    let engine_bin = Path::new(&eng.binary);
    if sha256_file(engine_bin)? != eng.sha256 { bail!("mistralrs engine digest mismatch"); }

    let docs = load_stage_prompts(&reg, stage, &ckpt.representation)?;
    let uqff_dir = uqff_path.parent().context("uqff_file missing parent dir")?;
    let uqff_name = uqff_path.file_name().and_then(|s| s.to_str()).context("utf8 uqff name")?;
    let log_path = out_dir.join(format!("{arm_id}.server.log"));
    let mut srv = MistralServer::start_configured(
        engine_bin, uqff_dir, None, None, Some(uqff_name), KV_TOKENS,
        &docs[0].3.cir_json_schema, &log_path, current_cgroup_dir(), MAX_SEQS, PREFIX_CACHE_N,
    )?;

    let (mut run_rcpts, mut written_sha, mut prompts_sha) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut total_errors = 0usize;
    for (key, suffix, p_sha, doc) in &docs {
        prompts_sha.insert(key.as_str(), p_sha.as_str());
        let (fname, sha, summary, errs) = run_prompt_doc(&mut srv, arm_id, suffix, doc, out_dir)?;
        written_sha.insert(fname, sha);
        run_rcpts.insert((*suffix).to_string(), summary);
        total_errors += errs;
    }

    let (cold_load_ms, peak_vram_bytes, peak_ram_bytes) = (srv.cold_load_ms, srv.peak_vram_bytes, srv.peak_ram_bytes);
    let constrained_style = srv.constrained_style.clone();
    let final_vram_bytes = srv.shutdown();
    let (vram_cap_ok, zero_retained_vram_ok) = (peak_vram_bytes <= BLADE_VRAM_CAP_BYTES, final_vram_bytes == 0);
    let receipt = json!({
        "schema": "violet-x44-study-gpu-slot-receipt-v1", "slot": slot, "stage": stage.as_str(),
        "arm_id": arm_id, "representation": ckpt.representation, "max_seqs": MAX_SEQS,
        "prefix_cache_n": PREFIX_CACHE_N, "kv_tokens": KV_TOKENS, "from_uqff": uqff_name,
        "uqff_sha256": uqff_sha, "weights_sha256": w_sha, "train_receipt_sha256": tr_sha,
        "engine_sha256": eng.sha256, "prompts_sha256": prompts_sha,
        "constrained_style": constrained_style, "nomination_sha256": nomination.as_ref().map(|(_, s)| s.as_str()),
        "nomination": nomination.as_ref().map(|(n, _)| n), "cold_load_ms": cold_load_ms,
        "peak_vram_bytes": peak_vram_bytes, "peak_ram_bytes": peak_ram_bytes,
        "final_vram_bytes": final_vram_bytes, "vram_cap_bytes": BLADE_VRAM_CAP_BYTES,
        "vram_cap_ok": vram_cap_ok, "zero_retained_vram_ok": zero_retained_vram_ok,
        "errors": total_errors, "runs": run_rcpts, "written_files_sha256": written_sha,
    });
    let rcpt_raw = serde_json::to_string_pretty(&receipt)? + "\n";
    fs::write(out_dir.join("receipt.json"), &rcpt_raw)?;
    println!("{rcpt_raw}");
    if !vram_cap_ok || !zero_retained_vram_ok {
        bail!("VRAM hygiene failure: peak={peak_vram_bytes}B (cap={BLADE_VRAM_CAP_BYTES}B), final={final_vram_bytes}B");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_x44_study_slots_and_prompt_plan() {
        assert_eq!(parse_x44_study_slot("x44-study-calib-surface-ir").unwrap(), (StudyStage::Calib, "surface-ir"));
        assert_eq!(parse_x44_study_slot("x44-study-confirm256-direct-dnf").unwrap(), (StudyStage::Confirm256, "direct-dnf"));
        assert_eq!(parse_x44_study_slot("x44-study-legacy-confirm-theta0-sft1").unwrap(), (StudyStage::LegacyConfirm, "theta0-sft1"));
        assert!(parse_x44_study_slot("x44-study-calib-").is_err());
        assert!(parse_x44_study_slot("x44-screen-theta0-sft1").is_err());
        assert_eq!(StudyStage::Calib.prompt_plan("surface_ir"), vec![
            ("calib_lexical_surface_ir".into(), "calib_lexical"),
            ("calib_hybrid_surface_ir".into(), "calib_hybrid"),
        ]);
        assert_eq!(StudyStage::LegacyConfirm.prompt_plan("direct_dnf"), vec![("legacy_confirm_direct_dnf".into(), "legacy_confirm")]);
    }

    #[test]
    fn parses_study_prompts_doc_and_rejects_bad_nomination() {
        let sample = json!({
            "schema": "violet-x44-study-prompts-v1", "split": "train", "subset": "calib",
            "representation": "surface_ir", "retriever": "hybrid", "cir_json_schema": {"type": "object"},
            "system_prompts": {"thermal_interlock_v1": "SYS"},
            "schemas": {"thermal_interlock_v1": {"type": "object"}},
            "cases": [{"cluster_id": "x44-cal-00", "domain": "thermal_interlock_v1", "user_prompt": "U"}]
        });
        let raw = serde_json::to_vec(&sample).unwrap();
        let doc = parse_and_validate_prompts(&raw, StudyStage::Calib, "surface_ir", "calib_hybrid_surface_ir").unwrap();
        assert_eq!(doc.cases.len(), 1);
        assert!(parse_and_validate_prompts(&raw, StudyStage::Confirm256, "surface_ir", "confirm256_hybrid_surface_ir").is_err());

        assert!(load_confirm_nomination(Path::new("/tmp/x44-nonexistent-nomination-gate-test.json")).is_err());
        let bad_path = std::env::temp_dir().join("x44_bad_nom_test.json");
        fs::write(&bad_path, r#"{"nominated_arm":"a","nominated_retriever":"invalid","calib_report_sha256":"abc"}"#).unwrap();
        assert!(load_confirm_nomination(&bad_path).is_err());
        let ok_sha = "a".repeat(64);
        fs::write(&bad_path, format!(r#"{{"nominated_arm":"surface-ir","nominated_retriever":"hybrid","calib_report_sha256":"{ok_sha}"}}"#)).unwrap();
        let (nom, sha) = load_confirm_nomination(&bad_path).unwrap();
        assert_eq!(nom.nominated_arm, "surface-ir");
        assert!(is_hex64(&sha));
        let _ = fs::remove_file(&bad_path);
    }
}
