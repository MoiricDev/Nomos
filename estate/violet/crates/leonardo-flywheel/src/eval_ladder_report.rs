//! Timestamp/git provenance helpers and `workflow/report-run` FabricO11y custody reporter
//! for Study X-46 evaluation ladder runs.
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::runner_assets::REPO_ROOT;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportRunConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub script_path: Option<String>,
    #[serde(default = "default_study")]
    pub study: String,
    #[serde(default)]
    pub socket_path: Option<String>,
    #[serde(default)]
    pub state_dir: Option<String>,
    #[serde(default)]
    pub query_timeout_secs: u64,
    #[serde(default)]
    pub require_custody: bool,
    #[serde(default)]
    pub run_tag: Option<String>,
}

impl Default for ReportRunConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            script_path: None,
            study: default_study(),
            socket_path: None,
            state_dir: None,
            query_timeout_secs: 0,
            require_custody: false,
            run_tag: None,
        }
    }
}

pub fn epoch_secs_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn default_study() -> String {
    "X-46".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FabricReportOutcome {
    pub invoked: bool,
    pub exit_code: Option<i32>,
    pub status: String,
    pub run_id: String,
    pub detail: Option<Value>,
    pub error: Option<String>,
}

pub fn utc_rfc3339_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = mp + if mp < 10 { 3 } else { -9 };
    let yr = y + i64::from(mo <= 2);
    format!("{yr:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}+00:00")
}

pub fn git_head_revision() -> String {
    Command::new("git")
        .args(["-C", REPO_ROOT, "rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| s.len() == 40 || s.len() == 64)
        .unwrap_or_else(|| "0".repeat(40))
}

pub fn build_metron_cognitive_request(
    request_id: String,
    exp_domain: &str,
    canonical_prompt: String,
    deliberation_steps: Option<usize>,
    reserved_output_tokens: u64,
) -> Value {
    json!({
        "request_id": request_id,
        "domain": exp_domain,
        "canonical_prompt": canonical_prompt,
        "policy": {
            "min_steps": 1,
            "max_steps": deliberation_steps.unwrap_or(8),
            "max_total_energy": 10.0,
            "max_goal_discrepancy": 1.0,
            "max_uncertainty": 1.0,
            "max_risk": 1.0,
            "weights": [0.35, 0.25, 0.20, 0.15, 0.05],
            "require_symbolic_verification": true
        },
        "max_context_tokens": 4096,
        "reserved_output_tokens": reserved_output_tokens,
        "limits": {
            "input_bytes": 16 * 1024 * 1024,
            "output_bytes": 64 * 1024 * 1024,
            "memory_bytes": 2usize << 30,
            "work": 10_000_000,
            "timeout_ms": 45_000,
            "threads": 1
        }
    })
}

pub fn report_terminal_attempt(
    cfg: &ReportRunConfig,
    receipt_path: &Path,
    run_id: &str,
    arm_id: &str,
    dataset_sha: &str,
    result_sha: &str,
) -> Result<FabricReportOutcome> {
    let script = cfg
        .script_path
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(REPO_ROOT).join("workflow/report-run"));
    if !script.is_file() {
        if cfg.require_custody {
            bail!("missing workflow/report-run at {}", script.display());
        }
        return Ok(FabricReportOutcome {
            invoked: false,
            exit_code: None,
            status: "script_unavailable".into(),
            run_id: run_id.into(),
            detail: None,
            error: Some(format!("missing {}", script.display())),
        });
    }
    let mut cmd = Command::new(&script);
    cmd.arg(receipt_path)
        .args(["--study", &cfg.study, "--run-id", run_id, "--arm", arm_id])
        .args([
            "--dataset-sha256",
            dataset_sha,
            "--result-sha256",
            result_sha,
        ])
        .args(["--query-timeout", &cfg.query_timeout_secs.to_string()]);
    if let Some(sock) = &cfg.socket_path {
        cmd.args(["--socket", sock]);
    }
    if let Some(sdir) = &cfg.state_dir {
        cmd.args(["--state-dir", sdir]);
    }
    let out = cmd
        .output()
        .with_context(|| format!("spawning {}", script.display()))?;
    let code = out.status.code();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let detail = serde_json::from_str::<Value>(stdout.trim()).ok();
    let status = detail
        .as_ref()
        .and_then(|v| v.get("status"))
        .and_then(Value::as_str)
        .unwrap_or(if out.status.success() {
            "reported"
        } else {
            "failed"
        })
        .to_string();
    let err = (!out.status.success() && code != Some(2))
        .then(|| String::from_utf8_lossy(&out.stderr).trim().to_string());
    let local_ok = detail
        .as_ref()
        .and_then(|v| v.get("local_custody"))
        .and_then(Value::as_bool)
        == Some(true);
    if err.is_some() || (cfg.require_custody && code != Some(0) && !local_ok) {
        bail!("report-run failed for {run_id} (code={code:?}): {err:?}");
    }
    Ok(FabricReportOutcome {
        invoked: true,
        exit_code: code,
        status,
        run_id: run_id.into(),
        detail,
        error: err,
    })
}
