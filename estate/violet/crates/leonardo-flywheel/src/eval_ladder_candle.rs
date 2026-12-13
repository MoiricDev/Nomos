//! `BarbCandleCli` execution backend for Study X-46 evaluation ladder (`run-eval-ladder`).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::x45_study::X45StudyPromptsDoc;
use serde_json::{Value, json};

use crate::eval_ladder_backends::{
    BackendRunArtifacts, round3, verify_opt_sha, write_drafts_artifact,
};
use crate::sys_metrics::{
    current_cgroup_dir, sample_dmem_bytes, sample_proc_rss_bytes, wait_vram_zero,
};

fn draft_from_candle_value(
    cid: &str,
    arm_id: &str,
    mode: &str,
    parsed: Option<&Value>,
    fallback_ms: f64,
    exit_err: Option<String>,
) -> FrozenDraft {
    let raw_output = parsed
        .and_then(|v| v.get("raw_output"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let ptok = parsed
        .and_then(|v| v.get("prompt_tokens"))
        .and_then(Value::as_u64);
    let ctok = parsed
        .and_then(|v| {
            v.get("emitted_tokens")
                .or_else(|| v.get("completion_tokens"))
        })
        .and_then(Value::as_u64);
    let lat_ms = parsed
        .and_then(|v| {
            let ttft = v.get("ttft_ms").and_then(Value::as_f64).unwrap_or(0.0);
            let dec = v.get("decode_ms").and_then(Value::as_f64).unwrap_or(0.0);
            (ttft + dec > 0.0).then_some(ttft + dec)
        })
        .unwrap_or(fallback_ms);
    let err = exit_err.or_else(|| {
        parsed
            .and_then(|v| v.get("error"))
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    FrozenDraft {
        cluster_id: cid.into(),
        model_id: arm_id.into(),
        decoding_mode: mode.into(),
        raw_output,
        latency_ms: round3(lat_ms),
        prompt_tokens: ptok,
        completion_tokens: ctok,
        error: err,
        ticks: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_candle_batch(
    bin_p: &Path,
    arm_id: &str,
    mode: &str,
    doc: &X45StudyPromptsDoc,
    out_dir: &Path,
    suffix: &str,
    candle_rung: &str,
    model_path: &str,
    tokenizer_path: &str,
    config_path: Option<&str>,
    max_tokens: usize,
    tool_context: Option<&str>,
    cg: Option<&Path>,
    peak_vram: &mut u64,
    peak_ram: &mut u64,
) -> Result<Vec<FrozenDraft>> {
    let in_jsonl = out_dir.join(format!("candle_in_{arm_id}_{suffix}.jsonl"));
    let out_jsonl = out_dir.join(format!("candle_out_{arm_id}_{suffix}.jsonl"));
    {
        let mut writer = BufWriter::new(File::create(&in_jsonl)?);
        for case in &doc.cases {
            let row = json!({
                "cluster_id": case.cluster_id,
                "system_prompt": doc.system_prompts[&case.domain],
                "user_prompt": case.user_prompt,
            });
            writeln!(writer, "{row}")?;
        }
        writer.flush()?;
    }
    let mut cmd = Command::new(bin_p);
    cmd.args([
        "run-batch",
        "--rung",
        candle_rung,
        "--model",
        model_path,
        "--tokenizer",
        tokenizer_path,
        "--prompts-jsonl",
        &in_jsonl.display().to_string(),
        "--out-jsonl",
        &out_jsonl.display().to_string(),
        "--max-tokens",
        &max_tokens.to_string(),
    ]);
    if let Some(cfg) = config_path {
        cmd.args(["--config", cfg]);
    }
    if let Some(ctx) = tool_context {
        cmd.args(["--tool-context", ctx]);
    }
    let t0 = Instant::now();
    let mut child = cmd
        .spawn()
        .with_context(|| format!("spawning {}", bin_p.display()))?;
    let status = loop {
        *peak_vram = (*peak_vram).max(sample_dmem_bytes(cg));
        *peak_ram = (*peak_ram).max(sample_proc_rss_bytes(child.id()));
        if let Some(st) = child.try_wait()? {
            break st;
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if !status.success() {
        bail!("barb-candle run-batch exited {status}");
    }
    let mut by_id: BTreeMap<String, Value> = BTreeMap::new();
    let reader = BufReader::new(File::open(&out_jsonl)?);
    for line in reader.lines() {
        let raw = line?;
        if raw.trim().is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(raw.trim())
            && let Some(cid) = v.get("cluster_id").and_then(Value::as_str)
        {
            by_id.insert(cid.to_string(), v);
        }
    }
    let per_ms = wall_ms / (doc.cases.len().max(1) as f64);
    Ok(doc
        .cases
        .iter()
        .map(|case| match by_id.get(&case.cluster_id) {
            Some(v) => {
                draft_from_candle_value(&case.cluster_id, arm_id, mode, Some(v), per_ms, None)
            }
            None => draft_from_candle_value(
                &case.cluster_id,
                arm_id,
                mode,
                None,
                per_ms,
                Some("missing cluster_id in barb-candle run-batch output".into()),
            ),
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
pub fn run_barb_candle_cli(
    arm_id: &str,
    free_form: bool,
    doc: &X45StudyPromptsDoc,
    out_dir: &Path,
    suffix: &str,
    binary: &str,
    binary_sha256: Option<&str>,
    candle_rung: &str,
    model_path: &str,
    model_sha256: Option<&str>,
    tokenizer_path: &str,
    config_path: Option<&str>,
    max_tokens: usize,
    tool_context: Option<&str>,
    batch_mode: bool,
) -> Result<BackendRunArtifacts> {
    let bin_p = Path::new(binary);
    let _ = verify_opt_sha(bin_p, binary_sha256, "barb-candle")?;
    let _ = verify_opt_sha(Path::new(model_path), model_sha256, "candle-model")?;
    let cg = current_cgroup_dir();
    let mode = if free_form { "free" } else { "constrained" };
    let (mut peak_vram, mut peak_ram) = (sample_dmem_bytes(cg.as_deref()), 0u64);
    let drafts = if batch_mode {
        run_candle_batch(
            bin_p,
            arm_id,
            mode,
            doc,
            out_dir,
            suffix,
            candle_rung,
            model_path,
            tokenizer_path,
            config_path,
            max_tokens,
            tool_context,
            cg.as_deref(),
            &mut peak_vram,
            &mut peak_ram,
        )?
    } else {
        let mut out_drafts = Vec::with_capacity(doc.cases.len());
        for case in &doc.cases {
            let mut cmd = Command::new(bin_p);
            cmd.args([
                "run-baseline",
                "--rung",
                candle_rung,
                "--model",
                model_path,
                "--tokenizer",
                tokenizer_path,
                "--prompt",
                &case.user_prompt,
                "--max-tokens",
                &max_tokens.to_string(),
            ]);
            if let Some(cfg) = config_path {
                cmd.args(["--config", cfg]);
            }
            if let Some(ctx) = tool_context {
                cmd.args(["--tool-context", ctx]);
            }
            let t0 = Instant::now();
            let out = cmd
                .output()
                .with_context(|| format!("spawning {}", bin_p.display()))?;
            let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
            peak_vram = peak_vram.max(sample_dmem_bytes(cg.as_deref()));
            let stdout = String::from_utf8_lossy(&out.stdout);
            let parsed = serde_json::from_str::<Value>(stdout.trim()).ok();
            let exit_err = (!out.status.success()).then(|| {
                format!(
                    "barb-candle exit {}: {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                )
            });
            peak_ram = peak_ram.max(sample_proc_rss_bytes(std::process::id()));
            out_drafts.push(draft_from_candle_value(
                &case.cluster_id,
                arm_id,
                mode,
                parsed.as_ref(),
                wall_ms,
                exit_err,
            ));
        }
        out_drafts
    };
    let final_vram = wait_vram_zero(cg.as_deref(), Duration::from_secs(4));
    write_drafts_artifact(
        out_dir, arm_id, suffix, doc, mode, drafts, peak_vram, peak_ram, final_vram, false, None,
    )
}
