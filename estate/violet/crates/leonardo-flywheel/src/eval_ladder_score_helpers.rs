//! Types, rung discovery, H46a decoding, and summary builder for `score-x46-ladder`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::ValueEnum;
use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::cir::{DescriptorProposal, SpecFrameDescriptor};
use leonardo_lexical::surface_ir::{LowerOutcome, lower_to_core_cir, parse_h46a_proposal};
use leonardo_lexical::x44_study::frames::extract_balanced_json;
use leonardo_lexical::x44_study::stats::X44PairedContrast;
use leonardo_lexical::x45_study::score_helpers::decode_x45_candidate;
use leonardo_lexical::x45_study::{X45Representation, X45ScoreSplit};
use leonardo_lexical::x46_barb::X46EvalRepr;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sys_metrics::sha256_file;

pub const X46_EDGE_VRAM_CAP_BYTES: u64 = 3_072 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X46ScoreSplit {
    Trainfit,
    Trainholdout,
    Calib,
    Confirm256,
    Custodian1024,
    LegacyConfirm,
    SansioTrain,
    SansioHoldout,
    SansioBench48,
}

impl X46ScoreSplit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trainfit => "trainfit",
            Self::Trainholdout => "trainholdout",
            Self::Calib => "calib",
            Self::Confirm256 => "confirm256",
            Self::Custodian1024 => "custodian1024",
            Self::LegacyConfirm => "legacy_confirm",
            Self::SansioTrain => "sansio_train",
            Self::SansioHoldout => "sansio_holdout",
            Self::SansioBench48 => "sansio_bench48",
        }
    }

    pub fn is_sansio(self) -> bool {
        matches!(
            self,
            Self::SansioTrain | Self::SansioHoldout | Self::SansioBench48
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X46RungScoreSummary {
    pub rung_key: String,
    pub representation: String,
    pub total_roots: usize,
    pub joint_successes: usize,
    pub joint_success_rate: f64,
    pub wrong_admissions: usize,
    pub control_failures: usize,
    pub uncensored_ok: usize,
    pub syntax_errors: usize,
    pub out_of_contract_dnf_overflow: usize,
    pub out_of_contract_other: usize,
    pub timeouts: usize,
    pub compiled_count: usize,
    pub pure_sansio_count: usize,
    pub tests_passed_count: usize,
    pub p95_latency_ms: f64,
    pub p95_within_2500ms: bool,
    pub p95_within_5000ms: bool,
    pub peak_vram_bytes: Option<u64>,
    pub final_vram_bytes: Option<u64>,
    pub vram_within_3072mib: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X46LadderReport {
    pub schema: String,
    pub split: X46ScoreSplit,
    pub deadline_ms: u64,
    pub rung_summaries: BTreeMap<String, X46RungScoreSummary>,
    pub contrasts: Vec<X44PairedContrast>,
}

pub(crate) struct DiscoveredRung {
    pub key: String,
    pub repr: X46EvalRepr,
    pub drafts_path: PathBuf,
    pub peak_vram: Option<u64>,
    pub final_vram: Option<u64>,
}

fn parse_repr(s: &str) -> X46EvalRepr {
    match s {
        "h46a" => X46EvalRepr::H46a,
        "compact_sir" => X46EvalRepr::CompactSir,
        _ => X46EvalRepr::DirectDnf,
    }
}

pub(crate) fn decode_x46_candidate(
    draft: &FrozenDraft,
    repr: X46EvalRepr,
    desc: &SpecFrameDescriptor,
) -> (Option<DescriptorProposal>, bool, bool) {
    match repr {
        X46EvalRepr::DirectDnf => decode_x45_candidate(draft, X45Representation::DirectDnf, desc),
        X46EvalRepr::CompactSir => decode_x45_candidate(draft, X45Representation::CompactSir, desc),
        X46EvalRepr::H46a => {
            let allow_ext = draft.decoding_mode == "free";
            let parsed = parse_h46a_proposal(&draft.raw_output).or_else(|_| {
                if allow_ext {
                    extract_balanced_json(draft.raw_output.trim())
                        .ok_or_else(|| "no json".into())
                        .and_then(parse_h46a_proposal)
                } else {
                    Err("strict H46a parse failed".into())
                }
            });
            let Ok(h) = parsed else {
                return (None, false, false);
            };
            let Ok(sir) = h.to_surface_ir(desc) else {
                return (None, false, true);
            };
            match lower_to_core_cir(&sir, desc) {
                LowerOutcome::Lowered(l) => (Some(l.descriptor_proposal), false, false),
                LowerOutcome::OutOfContractDnfOverflow { .. } => (None, true, false),
                _ => (None, false, true),
            }
        }
    }
}

pub(crate) fn discover_rungs(runs_dir: &Path, split: X46ScoreSplit) -> Result<Vec<DiscoveredRung>> {
    let mut entries: Vec<PathBuf> = fs::read_dir(runs_dir)
        .with_context(|| format!("read_dir {}", runs_dir.display()))?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.is_dir())
        .collect();
    entries.sort();
    let mut out = Vec::new();
    for dir in entries {
        let rcpt_path = dir.join("receipt.json");
        if rcpt_path.is_file() {
            let val: Value = serde_json::from_slice(&fs::read(&rcpt_path)?)?;
            if let Some(sp) = val.get("split").and_then(Value::as_str)
                && sp != split.as_str()
            {
                continue;
            }
            let repr = parse_repr(
                val.get("representation")
                    .and_then(Value::as_str)
                    .unwrap_or("direct_dnf"),
            );
            let peak_vram = val.get("peak_vram_bytes").and_then(Value::as_u64);
            let final_vram = val.get("final_vram_bytes").and_then(Value::as_u64);
            let rung_id = val
                .get("rung_id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    dir.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                });
            if let Some(runs) = val.get("runs").and_then(Value::as_object) {
                for (suffix, info) in runs {
                    let Some(dp) = info.get("path").and_then(Value::as_str) else {
                        continue;
                    };
                    let dp_buf = PathBuf::from(dp);
                    if let Some(exp) = info.get("sha256").and_then(Value::as_str) {
                        let actual = sha256_file(&dp_buf)?;
                        if actual != exp {
                            anyhow::bail!("frozen drafts SHA-256 mismatch at {dp}");
                        }
                    }
                    let key = if runs.len() == 1 {
                        rung_id.clone()
                    } else {
                        format!("{rung_id}/{suffix}")
                    };
                    out.push(DiscoveredRung {
                        key,
                        repr,
                        drafts_path: dp_buf,
                        peak_vram,
                        final_vram,
                    });
                }
                continue;
            }
        }
        let mut files: Vec<PathBuf> = fs::read_dir(&dir)?
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with("drafts_") && n.ends_with(".json"))
            })
            .collect();
        files.sort();
        for f in files {
            let name = dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            out.push(DiscoveredRung {
                key: name,
                repr: X46EvalRepr::DirectDnf,
                drafts_path: f,
                peak_vram: None,
                final_vram: None,
            });
        }
    }
    let x45_split = match split {
        X46ScoreSplit::Trainfit => Some(X45ScoreSplit::Trainfit),
        X46ScoreSplit::Trainholdout => Some(X45ScoreSplit::Trainholdout),
        X46ScoreSplit::Calib => Some(X45ScoreSplit::Calib),
        X46ScoreSplit::Confirm256 => Some(X45ScoreSplit::Confirm256),
        X46ScoreSplit::Custodian1024 => None,
        X46ScoreSplit::LegacyConfirm => Some(X45ScoreSplit::LegacyConfirm),
        X46ScoreSplit::SansioTrain => Some(X45ScoreSplit::SansioTrain),
        X46ScoreSplit::SansioHoldout => Some(X45ScoreSplit::SansioHoldout),
        X46ScoreSplit::SansioBench48 => None,
    };
    if out.is_empty()
        && let Some(sp) = x45_split
        && let Ok(x45) =
            leonardo_lexical::x45_study::score_helpers::discover_slot_drafts(runs_dir, sp)
    {
        for d in x45 {
            out.push(DiscoveredRung {
                key: d.arm_key,
                repr: match d.repr {
                    X45Representation::CompactSir => X46EvalRepr::CompactSir,
                    X45Representation::DirectDnf => X46EvalRepr::DirectDnf,
                },
                drafts_path: d.drafts_path,
                peak_vram: None,
                final_vram: None,
            });
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_summary(
    r: &DiscoveredRung,
    total: usize,
    ok_n: usize,
    wa_n: usize,
    ctrl_n: usize,
    unc_ok: usize,
    syn_err: usize,
    ovf: usize,
    ooc: usize,
    timeouts: usize,
    comp: usize,
    pure: usize,
    pass: usize,
    p95: f64,
) -> X46RungScoreSummary {
    X46RungScoreSummary {
        rung_key: r.key.clone(),
        representation: r.repr.as_str().into(),
        total_roots: total,
        joint_successes: ok_n,
        joint_success_rate: ok_n as f64 / total.max(1) as f64,
        wrong_admissions: wa_n,
        control_failures: ctrl_n,
        uncensored_ok: unc_ok,
        syntax_errors: syn_err,
        out_of_contract_dnf_overflow: ovf,
        out_of_contract_other: ooc,
        timeouts,
        compiled_count: comp,
        pure_sansio_count: pure,
        tests_passed_count: pass,
        p95_latency_ms: p95,
        p95_within_2500ms: p95 <= 2_500.0,
        p95_within_5000ms: p95 <= 5_000.0,
        peak_vram_bytes: r.peak_vram,
        final_vram_bytes: r.final_vram,
        vram_within_3072mib: r.peak_vram.map(|p| p <= X46_EDGE_VRAM_CAP_BYTES),
    }
}
