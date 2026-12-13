//! Study X-34 report schema, Markdown writer, and SHA-256 helpers.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CohortSummary {
    pub cohort: String,
    pub n_clusters: usize,
    pub b0_cdcl_rate: f64,
    pub b0_reduced_rate: f64,
    pub h_cheap_rate: f64,
    pub oracle_menu_rate: f64,
    pub best_baseline_rate: f64,
    pub headroom_delta: f64,
    pub s_linear_rate: Option<f64>,
    pub s_sham_rate: Option<f64>,
    pub linear_vs_sham_delta: Option<f64>,
    pub curve_rates: BTreeMap<u64, BTreeMap<String, f64>>,
    pub stratum_primary_rates: BTreeMap<String, BTreeMap<String, f64>>,
    pub block1_primary_rates: BTreeMap<String, f64>,
    pub block2_primary_rates: BTreeMap<String, f64>,
    pub block_flips: usize,
    pub cold_start_ms: f64,
    pub warm_block1_ms: f64,
    pub warm_block2_ms: f64,
    pub mean_oracle_overhead_ms: f64,
}

#[derive(Serialize)]
pub struct X34Report {
    pub study: String,
    pub git_head: String,
    pub primary_deadline_ms: u64,
    pub k_choices: usize,
    pub triggered_learnability_test: bool,
    pub learned_weights: Option<[f64; 6]>,
    pub dev: CohortSummary,
    pub confirm: Option<CohortSummary>,
    pub recommendation: String,
}

pub fn write_markdown_report(path: &Path, r: &X34Report, sha: &str) -> Result<(), String> {
    let mut md = format!(
        "# Study X-34: CPU Oracle Search-Headroom Screen\n\n\
         - **Git HEAD**: `{}`\n\
         - **Primary deadline**: {} ms warm (cold start measured separately)\n\
         - **Decision**: {}\n\
         - **result.json SHA-256**: `{sha}`\n\n",
        r.git_head, r.primary_deadline_ms, r.recommendation
    );
    for c in [&r.dev].into_iter().chain(r.confirm.iter()) {
        md.push_str(&format!(
            "## Cohort `{}` (N = {})\n\n\
             | Arm | 250 ms | 500 ms | 2,000 ms (Primary) | 10,000 ms |\n\
             | --- | ---: | ---: | ---: | ---: |\n",
            c.cohort, c.n_clusters
        ));
        for arm in ["B0-cdcl", "B0-reduced", "H-cheap", "Oracle-menu", "S-linear", "S-sham"] {
            if c.curve_rates[&2_000].contains_key(arm) {
                md.push_str(&format!(
                    "| {arm} | {:.4} | {:.4} | {:.4} | {:.4} |\n",
                    c.curve_rates[&250][arm],
                    c.curve_rates[&500][arm],
                    c.curve_rates[&2_000][arm],
                    c.curve_rates[&10_000][arm],
                ));
            }
        }
        md.push_str("\nPer-stratum primary (2,000 ms) certified rates:\n\n");
        for (stratum, map) in &c.stratum_primary_rates {
            let line: Vec<String> = map.iter().map(|(k, v)| format!("{k}={v:.4}")).collect();
            md.push_str(&format!("- `{stratum}`: {}\n", line.join(", ")));
        }
        md.push_str(&format!(
            "\nHeadroom delta = `{:+.4}` (cold={:.1} ms, block1={:.1} ms, block2={:.1} ms, block_flips={}, mean overhead={:.4} ms).\n\n",
            c.headroom_delta, c.cold_start_ms, c.warm_block1_ms, c.warm_block2_ms, c.block_flips, c.mean_oracle_overhead_ms
        ));
    }
    fs::write(path, md).map_err(|e| e.to_string())
}

pub fn read_git_head(root: &Path) -> String {
    Command::new("git")
        .args(["-C", root.to_str().unwrap_or("."), "rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

pub fn hex_sha256(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let out: [u8; 32] = h.finalize().into();
    out.iter().map(|b| format!("{b:02x}")).collect()
}
