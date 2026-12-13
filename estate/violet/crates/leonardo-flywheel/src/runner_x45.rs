//! Pure-Rust Study X-45 Blade GPU slot runner (`x45-study-<stage>-<arm>`):
//! boots each `Q8_0` UQFF checkpoint once (`max_seqs=1, kv_tokens=1536, prefix_cache_n=16`
//! with safe `0` fallback), supports all 7 stages including free-form `sansio-*`,
//! enforces `x45_confirm_nomination.json` custody, and enforces `<= 3,584 MiB` peak / `0 B` retained VRAM.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::Split;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::archive_receipt::verify_bf16_checkpoint_dir;
use crate::mistral_srv::{ChatReply, MistralServer};
use crate::runner_assets::{EngineEntry, FrozenDraftFileOut, REPO_ROOT};
use crate::sys_metrics::{current_cgroup_dir, sha256_bytes, sha256_file};
use crate::x41_manifest::BLADE_VRAM_CAP_BYTES;
use crate::x41_srv::{GenParams, chat_messages, complete_custom};

pub const X45_STUDY_RUNS: &str = "/data/violet/x45-runs";
const NOMINATION_FILE: &str = "x45_confirm_nomination.json";
const KV_TOKENS: usize = 1536;
const MAX_SEQS: usize = 1;
const PREFIX_CACHE_N: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudyStage {
    TrainFit, TrainHoldout, Calib, Confirm256, LegacyConfirm, SansIoTrain, SansIoHoldout,
}

impl StudyStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TrainFit => "trainfit", Self::TrainHoldout => "trainholdout",
            Self::Calib => "calib", Self::Confirm256 => "confirm256",
            Self::LegacyConfirm => "legacy_confirm", Self::SansIoTrain => "sansio_train",
            Self::SansIoHoldout => "sansio_holdout",
        }
    }
    pub fn expected_split(self) -> Split {
        match self {
            Self::TrainFit | Self::TrainHoldout | Self::Calib | Self::SansIoTrain => Split::Train,
            Self::Confirm256 | Self::LegacyConfirm | Self::SansIoHoldout => Split::Confirm,
        }
    }
    pub fn requires_nomination(self) -> bool {
        matches!(self, Self::Confirm256 | Self::LegacyConfirm | Self::SansIoHoldout)
    }
    pub fn is_free_form(self) -> bool {
        matches!(self, Self::SansIoTrain | Self::SansIoHoldout)
    }
    pub fn prompt_plan(self, rep: &str) -> Vec<(String, &'static str)> {
        match self {
            Self::TrainFit => vec![(format!("trainfit_lexical_{rep}"), "trainfit_lexical"), (format!("trainfit_hybrid_{rep}"), "trainfit_hybrid")],
            Self::TrainHoldout => vec![(format!("trainholdout_lexical_{rep}"), "trainholdout_lexical"), (format!("trainholdout_hybrid_{rep}"), "trainholdout_hybrid")],
            Self::Calib => vec![(format!("calib_lexical_{rep}"), "calib_lexical"), (format!("calib_hybrid_{rep}"), "calib_hybrid")],
            Self::Confirm256 => vec![(format!("confirm256_lexical_{rep}"), "confirm256_lexical"), (format!("confirm256_hybrid_{rep}"), "confirm256_hybrid")],
            Self::LegacyConfirm => vec![(format!("legacy_confirm_{rep}"), "legacy_confirm")],
            Self::SansIoTrain => vec![("sansio_train".into(), "sansio_train")],
            Self::SansIoHoldout => vec![("sansio_holdout".into(), "sansio_holdout")],
        }
    }
}

#[derive(Deserialize)]
struct X45StudyCheckpointRef {
    dir: String, weights_sha256: String, train_receipt_sha256: String,
    uqff_file: String, uqff_sha256: String, representation: String,
}

#[derive(Deserialize)]
struct X45StudyGpuManifest {
    schema: String, slots: Vec<String>, binary: String, binary_sha256: String,
    prompts_paths: BTreeMap<String, String>, prompts_sha256: BTreeMap<String, String>,
    checkpoints: BTreeMap<String, X45StudyCheckpointRef>, engines: BTreeMap<String, EngineEntry>,
}

#[derive(Debug, Deserialize)]
struct X45StudyPromptCase { cluster_id: String, domain: String, user_prompt: String }

#[derive(Debug, Deserialize)]
pub struct X45StudyPromptsDoc {
    pub schema: String, pub split: Split, pub subset: String,
    pub representation: String, pub retriever: String, pub cir_json_schema: Value,
    pub system_prompts: BTreeMap<String, String>, pub schemas: BTreeMap<String, Value>,
    cases: Vec<X45StudyPromptCase>,
}
impl X45StudyPromptsDoc { pub fn case_count(&self) -> usize { self.cases.len() } }

#[derive(Debug, Deserialize, Serialize)]
pub struct X45ConfirmNomination {
    pub nominated_arm: String, pub nominated_retriever: String,
    #[serde(default)] pub calib_report_sha256: Option<String>,
    #[serde(default)] pub trainholdout_report_sha256: Option<String>,
    #[serde(flatten)] pub extra: BTreeMap<String, Value>,
}

fn round3(v: f64) -> f64 { (v * 1000.0).round() / 1000.0 }
fn is_hex64(s: &str) -> bool { s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) }

pub fn parse_x45_study_slot(slot: &str) -> Result<(StudyStage, &str)> {
    const PREFIXES: &[(&str, StudyStage)] = &[
        ("x45-study-trainfit-", StudyStage::TrainFit), ("x45-study-trainholdout-", StudyStage::TrainHoldout),
        ("x45-study-calib-", StudyStage::Calib), ("x45-study-confirm256-", StudyStage::Confirm256),
        ("x45-study-legacy-confirm-", StudyStage::LegacyConfirm),
        ("x45-study-sansio-train-", StudyStage::SansIoTrain), ("x45-study-sansio-holdout-", StudyStage::SansIoHoldout),
    ];
    for &(prefix, stage) in PREFIXES {
        if let Some(arm) = slot.strip_prefix(prefix) {
            if arm.is_empty() || !arm.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) {
                bail!("invalid arm_id in X-45 study slot `{slot}`");
            }
            return Ok((stage, arm));
        }
    }
    bail!("invalid X-45 study slot `{slot}`")
}

pub fn load_x45_confirm_nomination(path: &Path) -> Result<(X45ConfirmNomination, String)> {
    let raw = fs::read(path).with_context(|| format!("missing pre-confirm nomination gate `{}`", path.display()))?;
    let sha = sha256_bytes(&raw);
    let nom: X45ConfirmNomination = serde_json::from_slice(&raw)
        .with_context(|| format!("invalid JSON in pre-confirm nomination `{}`", path.display()))?;
    let report_sha_ok = [
        nom.calib_report_sha256.as_deref(),
        nom.trainholdout_report_sha256.as_deref(),
        nom.extra.get("report_sha256").and_then(|v| v.as_str()),
    ].into_iter().flatten().any(is_hex64);
    if nom.nominated_arm.is_empty()
        || (nom.nominated_retriever != "lexical" && nom.nominated_retriever != "hybrid")
        || !report_sha_ok
    {
        bail!("invalid fields in x45_confirm_nomination.json");
    }
    Ok((nom, sha))
}

pub fn parse_and_validate_x45_prompts(raw: &[u8], stage: StudyStage, expected_rep: &str, key: &str) -> Result<X45StudyPromptsDoc> {
    let doc: X45StudyPromptsDoc = serde_json::from_slice(raw).with_context(|| format!("parsing `{key}`"))?;
    if doc.schema != "violet-x45-study-prompts-v1" { bail!("unexpected prompts schema `{}` for `{key}`", doc.schema); }
    if doc.split != stage.expected_split() { bail!("custody mismatch for `{key}`: {:?} != {:?}", doc.split, stage.expected_split()); }
    if doc.subset != stage.as_str() { bail!("subset mismatch for `{key}`: `{}` != `{}`", doc.subset, stage.as_str()); }
    let rep_ok = if stage.is_free_form() { doc.representation == "shared" || doc.representation == expected_rep }
        else { doc.representation == expected_rep };
    if !rep_ok { bail!("representation mismatch for `{key}`: `{}` != `{expected_rep}`", doc.representation); }
    if doc.retriever.is_empty() || doc.cases.is_empty() { bail!("prompts `{key}` missing retriever or 0 cases"); }
    for c in &doc.cases {
        if c.cluster_id.is_empty() { bail!("prompts `{key}` has empty cluster_id"); }
        if !doc.system_prompts.contains_key(&c.domain) { bail!("prompts `{key}` missing system_prompts[{}]", c.domain); }
        if !stage.is_free_form() && !doc.schemas.contains_key(&c.domain) { bail!("prompts `{key}` missing schemas[{}]", c.domain); }
    }
    Ok(doc)
}

fn load_stage_prompts(reg: &X45StudyGpuManifest, stage: StudyStage, rep: &str) -> Result<Vec<(String, &'static str, String, X45StudyPromptsDoc)>> {
    let mut loaded = Vec::new();
    for (key, suffix) in stage.prompt_plan(rep) {
        let path = reg.prompts_paths.get(&key).with_context(|| format!("missing prompts_paths[{key}]"))?;
        let exp = reg.prompts_sha256.get(&key).with_context(|| format!("missing prompts_sha256[{key}]"))?;
        let raw = fs::read(path).with_context(|| format!("reading X-45 prompts `{path}`"))?;
        let sha = sha256_bytes(&raw);
        if &sha != exp { bail!("X-45 prompts `{key}` SHA-256 mismatch: {sha} != {exp}"); }
        loaded.push((key.clone(), suffix, sha, parse_and_validate_x45_prompts(&raw, stage, rep, &key)?));
    }
    Ok(loaded)
}

fn to_draft(cid: &str, arm_id: &str, mode: &str, r: ChatReply) -> FrozenDraft {
    FrozenDraft {
        cluster_id: cid.to_string(), model_id: arm_id.to_string(), decoding_mode: mode.to_string(),
        raw_output: r.raw_output, latency_ms: round3(r.latency_ms),
        prompt_tokens: r.prompt_tokens, completion_tokens: r.completion_tokens, error: r.error, ticks: None,
    }
}

fn run_prompt_doc(
    srv: &mut MistralServer, arm_id: &str, suffix: &str, free_form: bool, doc: &X45StudyPromptsDoc, out_dir: &Path,
) -> Result<(String, String, Value, usize)> {
    let mode = if free_form { "free" } else { "constrained" };
    let mut drafts = Vec::with_capacity(doc.cases.len());
    for case in &doc.cases {
        let params = if free_form {
            GenParams { temperature: 0.0, top_p: None, seed: 42, max_tokens: 384, schema: None, timeout_secs: 45 }
        } else {
            GenParams { temperature: 0.0, top_p: None, seed: 42, max_tokens: 220, schema: Some(("x45_proposal", &doc.schemas[&case.domain])), timeout_secs: 45 }
        };
        let msgs = chat_messages(&doc.system_prompts[&case.domain], &case.user_prompt);
        drafts.push(to_draft(&case.cluster_id, arm_id, mode, complete_custom(srv, &msgs, &params)));
    }
    let count = drafts.len();
    let errors = drafts.iter().filter(|d| d.error.is_some()).count();
    let mean_lat = drafts.iter().map(|d| d.latency_ms).sum::<f64>() / (count.max(1) as f64);
    let fname = format!("drafts_{arm_id}_{suffix}.json");
    let out_doc = FrozenDraftFileOut {
        schema: "violet-x45-study-frozen-drafts-v1".into(), split: doc.split,
        model_id: arm_id.to_string(), decoding_mode: mode.to_string(), k_ticks: 1, drafts,
    };
    let out_file = out_dir.join(&fname);
    let raw = (serde_json::to_string_pretty(&out_doc)? + "\n").into_bytes();
    let sha = sha256_bytes(&raw);
    fs::write(&out_file, &raw)?;
    Ok((fname, sha.clone(), json!({
        "path": out_file.display().to_string(), "sha256": sha, "retriever": doc.retriever,
        "decoding_mode": mode, "count": count, "errors": errors, "mean_latency_ms": round3(mean_lat),
    }), errors))
}

pub fn run_x45_study_slot(slot: &str, out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)?;
    let (stage, arm_id) = parse_x45_study_slot(slot)?;
    let nomination = if stage.requires_nomination() {
        Some(load_x45_confirm_nomination(&Path::new(X45_STUDY_RUNS).join(NOMINATION_FILE))?)
    } else { None };
    let reg: X45StudyGpuManifest = serde_json::from_str(
        &fs::read_to_string(Path::new(REPO_ROOT).join("experiments/X-45/study_gpu.json"))?,
    )?;
    if reg.schema != "violet-x45-study-rust-gpu-v1" || !reg.slots.iter().any(|s| s == slot)
        || reg.binary.is_empty() || !is_hex64(&reg.binary_sha256)
    {
        bail!("unsupported X-45 study slot `{slot}` or invalid experiments/X-45/study_gpu.json");
    }
    let ckpt = reg.checkpoints.get(arm_id).with_context(|| format!("missing checkpoints[{arm_id}]"))?;
    if ckpt.representation != "direct_dnf" && ckpt.representation != "compact_sir" {
        bail!("invalid checkpoint representation `{}` for {arm_id}", ckpt.representation);
    }
    let bf16_ver = verify_bf16_checkpoint_dir(
        Path::new(&ckpt.dir), &ckpt.weights_sha256, &ckpt.train_receipt_sha256, arm_id,
    )?;
    let (w_sha, tr_sha) = (&ckpt.weights_sha256, &ckpt.train_receipt_sha256);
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
    let (mut srv, actual_prefix_cache_n) = match MistralServer::start_configured(
        engine_bin, uqff_dir, None, None, Some(uqff_name), KV_TOKENS,
        &docs[0].3.cir_json_schema, &log_path, current_cgroup_dir(), MAX_SEQS, PREFIX_CACHE_N,
    ) {
        Ok(s) => (s, PREFIX_CACHE_N),
        Err(err) => {
            eprintln!("[x45] prefix_cache_n={PREFIX_CACHE_N} boot failed ({err:#}); falling back to 0");
            (MistralServer::start_configured(
                engine_bin, uqff_dir, None, None, Some(uqff_name), KV_TOKENS,
                &docs[0].3.cir_json_schema, &log_path, current_cgroup_dir(), MAX_SEQS, 0,
            )?, 0)
        }
    };

    let (mut run_rcpts, mut written_sha, mut prompts_sha) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut total_errors = 0usize;
    for (key, suffix, p_sha, doc) in &docs {
        prompts_sha.insert(key.as_str(), p_sha.as_str());
        let (fname, sha, summary, errs) = run_prompt_doc(&mut srv, arm_id, suffix, stage.is_free_form(), doc, out_dir)?;
        written_sha.insert(fname, sha);
        run_rcpts.insert((*suffix).to_string(), summary);
        total_errors += errs;
    }

    let (cold_load_ms, peak_vram_bytes, peak_ram_bytes) = (srv.cold_load_ms, srv.peak_vram_bytes, srv.peak_ram_bytes);
    let constrained_style = srv.constrained_style.clone();
    let final_vram_bytes = srv.shutdown();
    let (vram_cap_ok, zero_retained_vram_ok) = (peak_vram_bytes <= BLADE_VRAM_CAP_BYTES, final_vram_bytes == 0);
    let receipt = json!({
        "schema": "violet-x45-study-gpu-slot-receipt-v1", "slot": slot, "stage": stage.as_str(),
        "arm_id": arm_id, "representation": ckpt.representation, "max_seqs": MAX_SEQS,
        "prefix_cache_n": actual_prefix_cache_n, "kv_tokens": KV_TOKENS, "from_uqff": uqff_name,
        "uqff_sha256": uqff_sha, "weights_sha256": w_sha, "train_receipt_sha256": tr_sha,
        "bf16_evicted_to_drive": bf16_ver.evicted_to_drive,
        "evicted_receipt_path": bf16_ver.archive_receipt_path,
        "evicted_receipt_sha256": bf16_ver.archive_receipt_sha256,
        "engine_sha256": eng.sha256, "prompts_sha256": prompts_sha, "constrained_style": constrained_style,
        "nomination_sha256": nomination.as_ref().map(|(_, s)| s.as_str()), "nomination": nomination.as_ref().map(|(n, _)| n),
        "cold_load_ms": cold_load_ms, "peak_vram_bytes": peak_vram_bytes, "peak_ram_bytes": peak_ram_bytes,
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
