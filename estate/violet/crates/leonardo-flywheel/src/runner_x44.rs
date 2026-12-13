//! Pure-Rust Study X-44-Screen Blade GPU slot runner (`x44-screen-<arm>`).
//! Boots each `Q8_0` UQFF checkpoint once (`max_seqs=1` for `K=1`-only arms,
//! `max_seqs=3, prefix_cache_n=0` for `K=1 + menu3` arms) across all 5 public
//! diagnostic prompt views and optional `menu3` (`canonical`, `raw`) under `<= 3,584 MiB` VRAM.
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
use crate::x41_srv::{GenParams, chat_messages, complete_batch_concurrent, complete_custom};

pub const X44_SCREEN_RUNS: &str = "/data/violet/x44-screen";
const ALL_VIEWS: [&str; 5] = [
    "canonical", "alpha_direct_panel_a", "alpha_direct_panel_b", "alpha_bound", "raw",
];
const MENU3_VIEWS: [&str; 2] = ["canonical", "raw"];
const KV_TOKENS: usize = 2048;
const PREFIX_CACHE_N: usize = 0;

#[derive(Deserialize)]
struct X44CheckpointRef {
    dir: String,
    weights_sha256: String,
    train_receipt_sha256: String,
    uqff_file: String,
    uqff_sha256: String,
    run_menu3: bool,
}

#[derive(Deserialize)]
struct X44GpuManifest {
    schema: String,
    slots: Vec<String>,
    binary: String,
    binary_sha256: String,
    prompts_paths: BTreeMap<String, String>,
    prompts_sha256: BTreeMap<String, String>,
    checkpoints: BTreeMap<String, X44CheckpointRef>,
    engines: BTreeMap<String, EngineEntry>,
}

#[derive(Deserialize)]
struct X44PublicId { cluster_id: String }

#[derive(Deserialize)]
struct X44PromptCase {
    #[serde(default)] cluster_id: Option<String>,
    #[serde(default)] public: Option<X44PublicId>,
    user_prompt: String,
}

impl X44PromptCase {
    fn id(&self) -> Result<&str> {
        let id = self.public.as_ref().map(|p| p.cluster_id.as_str())
            .or(self.cluster_id.as_deref())
            .context("X-44-Screen prompt case missing cluster_id")?;
        if id.is_empty() { bail!("X-44-Screen prompt case has empty cluster_id"); }
        Ok(id)
    }
}

#[derive(Deserialize)]
struct X44PromptsDoc {
    split: Split,
    system_prompt: String,
    cir_json_schema: Value,
    cases: Vec<X44PromptCase>,
}

#[derive(Serialize)]
struct X44Menu3Case { cluster_id: String, drafts: Vec<FrozenDraft> }

#[derive(Serialize)]
struct X44Menu3FileOut {
    schema: String,
    arm_id: String,
    view: String,
    cases: Vec<X44Menu3Case>,
}

fn round3(v: f64) -> f64 { (v * 1000.0).round() / 1000.0 }

fn gen_params<'a>(temperature: f64, top_p: Option<f64>, seed: u64, schema: &'a Value) -> GenParams<'a> {
    GenParams { temperature, top_p, seed, max_tokens: 180, schema: Some(("cir_proposal", schema)), timeout_secs: 45 }
}

fn to_draft(cid: &str, arm_id: &str, r: ChatReply) -> FrozenDraft {
    FrozenDraft {
        cluster_id: cid.to_string(), model_id: arm_id.to_string(),
        decoding_mode: "constrained".into(), raw_output: r.raw_output,
        latency_ms: round3(r.latency_ms), prompt_tokens: r.prompt_tokens,
        completion_tokens: r.completion_tokens, error: r.error, ticks: None,
    }
}

fn write_json_sha<T: Serialize>(out_dir: &Path, fname: &str, doc: &T) -> Result<(PathBuf, String)> {
    let out_file = out_dir.join(fname);
    let raw = (serde_json::to_string_pretty(doc)? + "\n").into_bytes();
    let sha = sha256_bytes(&raw);
    fs::write(&out_file, &raw)?;
    Ok((out_file, sha))
}

fn parse_x44_screen_slot(slot: &str) -> Result<&str> {
    let arm = slot.strip_prefix("x44-screen-").with_context(|| format!("invalid X-44-Screen slot `{slot}`"))?;
    if arm.is_empty() { bail!("empty arm_id in X-44-Screen slot `{slot}`"); }
    Ok(arm)
}

fn load_and_verify_views(reg: &X44GpuManifest) -> Result<BTreeMap<String, (String, X44PromptsDoc)>> {
    let mut loaded = BTreeMap::new();
    for view in ALL_VIEWS {
        let path = reg.prompts_paths.get(view).with_context(|| format!("missing prompts_paths[{view}]"))?;
        let exp = reg.prompts_sha256.get(view).with_context(|| format!("missing prompts_sha256[{view}]"))?;
        let raw = fs::read(path).with_context(|| format!("reading X-44-Screen prompts `{path}`"))?;
        let sha = sha256_bytes(&raw);
        if &sha != exp { bail!("X-44-Screen prompts `{view}` SHA-256 mismatch: {sha} != {exp}"); }
        let doc: X44PromptsDoc = serde_json::from_slice(&raw).with_context(|| format!("parsing `{view}`"))?;
        if doc.split != Split::Train { bail!("custody violation: `{view}` split {:?} != Train", doc.split); }
        if doc.cases.is_empty() { bail!("X-44-Screen prompts `{view}` has 0 cases"); }
        for c in &doc.cases { let _ = c.id()?; }
        loaded.insert(view.to_string(), (sha, doc));
    }
    Ok(loaded)
}

fn run_k1_view(
    srv: &mut MistralServer, arm_id: &str, view: &str, doc: &X44PromptsDoc, out_dir: &Path,
) -> Result<(String, String, Value, usize)> {
    let params = gen_params(0.0, None, 42, &doc.cir_json_schema);
    let mut drafts = Vec::with_capacity(doc.cases.len());
    for case in &doc.cases {
        let msgs = chat_messages(&doc.system_prompt, &case.user_prompt);
        drafts.push(to_draft(case.id()?, arm_id, complete_custom(srv, &msgs, &params)));
    }
    let count = drafts.len();
    let errors = drafts.iter().filter(|d| d.error.is_some()).count();
    let mean_lat = drafts.iter().map(|d| d.latency_ms).sum::<f64>() / (count.max(1) as f64);
    let fname = format!("drafts_{arm_id}_{view}_k1.json");
    let out_doc = FrozenDraftFileOut {
        schema: "violet-x44-screen-frozen-drafts-v1".into(), split: doc.split,
        model_id: arm_id.to_string(), decoding_mode: "constrained".into(), k_ticks: 1, drafts,
    };
    let (out_file, sha) = write_json_sha(out_dir, &fname, &out_doc)?;
    Ok((fname, sha.clone(), json!({
        "path": out_file.display().to_string(), "sha256": sha,
        "count": count, "errors": errors, "mean_latency_ms": round3(mean_lat),
    }), errors))
}

fn run_menu3_view(
    srv: &mut MistralServer, arm_id: &str, view: &str, doc: &X44PromptsDoc, out_dir: &Path,
) -> Result<(String, String, Value, usize)> {
    let specs = [
        gen_params(0.0, None, 42, &doc.cir_json_schema),
        gen_params(0.7, Some(0.95), 101, &doc.cir_json_schema),
        gen_params(0.9, Some(0.95), 202, &doc.cir_json_schema),
    ];
    let mut cases = Vec::with_capacity(doc.cases.len());
    let (mut errors, mut total_wall_ms) = (0usize, 0.0f64);
    for case in &doc.cases {
        let cid = case.id()?;
        let msgs = chat_messages(&doc.system_prompt, &case.user_prompt);
        let (replies, wall_ms) = complete_batch_concurrent(srv, &msgs, &specs);
        total_wall_ms += wall_ms;
        let drafts: Vec<FrozenDraft> = replies.into_iter().map(|r| {
            if r.error.is_some() { errors += 1; }
            to_draft(cid, arm_id, r)
        }).collect();
        cases.push(X44Menu3Case { cluster_id: cid.to_string(), drafts });
    }
    let count = cases.len();
    let fname = format!("menu3_{arm_id}_{view}.json");
    let out_doc = X44Menu3FileOut {
        schema: "violet-x44-screen-menu3-v1".into(),
        arm_id: arm_id.to_string(), view: view.to_string(), cases,
    };
    let (out_file, sha) = write_json_sha(out_dir, &fname, &out_doc)?;
    Ok((fname, sha.clone(), json!({
        "path": out_file.display().to_string(), "sha256": sha, "count": count,
        "drafts_per_case": 3, "errors": errors,
        "mean_batch_wall_ms": round3(total_wall_ms / (count.max(1) as f64)),
    }), errors))
}

pub fn run_x44_screen_slot(slot: &str, out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)?;
    let reg: X44GpuManifest = serde_json::from_str(
        &fs::read_to_string(Path::new(REPO_ROOT).join("experiments/X-44/gpu.json"))?,
    )?;
    if reg.schema != "violet-x44-screen-rust-gpu-v1" || !reg.slots.iter().any(|s| s == slot)
        || reg.binary.is_empty() || reg.binary_sha256.len() != 64
    {
        bail!("unsupported X-44-Screen slot `{slot}` or invalid experiments/X-44/gpu.json");
    }
    let arm_id = parse_x44_screen_slot(slot)?;
    let ckpt = reg.checkpoints.get(arm_id).with_context(|| format!("missing checkpoints[{arm_id}]"))?;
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

    let views = load_and_verify_views(&reg)?;
    let uqff_dir = uqff_path.parent().context("uqff_file missing parent dir")?;
    let uqff_name = uqff_path.file_name().and_then(|s| s.to_str()).context("utf8 uqff name")?;
    let max_seqs = if ckpt.run_menu3 { 3 } else { 1 };
    let log_path = out_dir.join(format!("{arm_id}.server.log"));
    let mut srv = MistralServer::start_configured(
        engine_bin, uqff_dir, None, None, Some(uqff_name), KV_TOKENS,
        &views["canonical"].1.cir_json_schema, &log_path, current_cgroup_dir(), max_seqs, PREFIX_CACHE_N,
    )?;

    let (mut k1_rcpts, mut m3_rcpts, mut written_sha) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut total_errors = 0usize;
    for view in ALL_VIEWS {
        let (fname, sha, summary, errs) = run_k1_view(&mut srv, arm_id, view, &views[view].1, out_dir)?;
        written_sha.insert(fname, sha);
        k1_rcpts.insert(view.to_string(), summary);
        total_errors += errs;
    }
    if ckpt.run_menu3 {
        for view in MENU3_VIEWS {
            let (fname, sha, summary, errs) = run_menu3_view(&mut srv, arm_id, view, &views[view].1, out_dir)?;
            written_sha.insert(fname, sha);
            m3_rcpts.insert(view.to_string(), summary);
            total_errors += errs;
        }
    }

    let (cold_load_ms, peak_vram_bytes, peak_ram_bytes) = (srv.cold_load_ms, srv.peak_vram_bytes, srv.peak_ram_bytes);
    let constrained_style = srv.constrained_style.clone();
    let final_vram_bytes = srv.shutdown();
    let vram_cap_ok = peak_vram_bytes <= BLADE_VRAM_CAP_BYTES;
    let zero_retained_vram_ok = final_vram_bytes == 0;
    let prompts_sha: BTreeMap<&str, &str> = views.iter().map(|(k, (s, _))| (k.as_str(), s.as_str())).collect();
    let receipt = json!({
        "schema": "violet-x44-screen-gpu-slot-receipt-v1",
        "slot": slot, "arm_id": arm_id, "run_menu3": ckpt.run_menu3,
        "max_seqs": max_seqs, "prefix_cache_n": PREFIX_CACHE_N, "kv_tokens": KV_TOKENS,
        "from_uqff": uqff_name, "uqff_sha256": uqff_sha, "weights_sha256": w_sha,
        "train_receipt_sha256": tr_sha, "engine_sha256": eng.sha256,
        "prompts_sha256": prompts_sha, "constrained_style": constrained_style,
        "cold_load_ms": cold_load_ms, "peak_vram_bytes": peak_vram_bytes,
        "peak_ram_bytes": peak_ram_bytes, "final_vram_bytes": final_vram_bytes,
        "vram_cap_bytes": BLADE_VRAM_CAP_BYTES, "vram_cap_ok": vram_cap_ok,
        "zero_retained_vram_ok": zero_retained_vram_ok, "errors": total_errors,
        "k1_views": k1_rcpts, "menu3_views": m3_rcpts, "written_files_sha256": written_sha,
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
    fn parses_slots_prompt_layouts_and_menu3_contract() {
        assert_eq!(parse_x44_screen_slot("x44-screen-theta0-sft1").unwrap(), "theta0-sft1");
        assert!(parse_x44_screen_slot("x43-dev-theta0").is_err());
        let flat: X44PromptCase = serde_json::from_str(r#"{"cluster_id":"x44-scr-a-00","user_prompt":"U"}"#).unwrap();
        assert_eq!(flat.id().unwrap(), "x44-scr-a-00");
        let nested: X44PromptCase = serde_json::from_str(r#"{"public":{"cluster_id":"x44-scr-b-01"},"user_prompt":"U"}"#).unwrap();
        assert_eq!(nested.id().unwrap(), "x44-scr-b-01");
        let m3 = X44Menu3FileOut {
            schema: "violet-x44-screen-menu3-v1".into(), arm_id: "theta0-sft1".into(), view: "canonical".into(),
            cases: vec![X44Menu3Case { cluster_id: "x44-scr-a-00".into(), drafts: vec![] }],
        };
        let v = serde_json::to_value(&m3).unwrap();
        assert_eq!(v["schema"], "violet-x44-screen-menu3-v1");
        assert_eq!(v["cases"][0]["cluster_id"], "x44-scr-a-00");
        assert!(v["cases"][0]["drafts"].is_array());
    }
}
