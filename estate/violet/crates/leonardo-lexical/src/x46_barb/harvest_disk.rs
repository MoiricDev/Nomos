//! Retained `Split::Train`-only disk harvesters (`X-02`, `X-13`, `X-15`, `X-16`, `X-25`,
//! `X-32`, `X-38`) and public `/data/violet/wsp-exercism-rust` Rust code transitions.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::harvest_audit::{ExperienceRecordV0, sha256_hex};

#[allow(clippy::too_many_arguments)]
fn make_record(
    prefix: &str,
    study_origin: &str,
    modality: &str,
    input_text: String,
    positive_transition: String,
    negative: Option<(String, &str)>,
    verifier_label: &str,
    metadata: BTreeMap<String, String>,
) -> ExperienceRecordV0 {
    let prompt_sha256 = sha256_hex(input_text.as_bytes());
    let key = format!("{prefix}|{prompt_sha256}|{positive_transition}");
    let record_id = format!("{prefix}-{}", &sha256_hex(key.as_bytes())[..16]);
    let (negative_transition, negative_kind) = match negative {
        Some((n, k)) => (Some(n), Some(k.to_string())),
        None => (None, None),
    };
    ExperienceRecordV0 {
        record_id,
        study_origin: study_origin.to_string(),
        modality: modality.to_string(),
        split: "train".to_string(),
        prompt_sha256,
        input_text,
        positive_transition,
        negative_transition,
        negative_kind,
        verifier_label: verifier_label.to_string(),
        metadata,
    }
}

fn require_or_skip(path: &Path, require: bool) -> Result<bool> {
    if path.exists() {
        Ok(true)
    } else if require {
        bail!("missing required retained train artifact: {}", path.display());
    } else {
        Ok(false)
    }
}

pub fn harvest_disk_train_artifacts(
    data_root: &Path,
    require_all: bool,
    out: &mut Vec<ExperienceRecordV0>,
) -> Result<()> {
    harvest_x02(data_root, require_all, out)?;
    harvest_x13(data_root, require_all, out)?;
    harvest_x15(data_root, require_all, out)?;
    harvest_x16(data_root, require_all, out)?;
    harvest_x25(data_root, require_all, out)?;
    harvest_x32(data_root, require_all, out)?;
    harvest_x38(data_root, require_all, out)?;
    super::harvest_exercism::harvest_exercism_rust(data_root, require_all, out)?;
    Ok(())
}

fn harvest_x02(data_root: &Path, require: bool, out: &mut Vec<ExperienceRecordV0>) -> Result<()> {
    for batch in ["first", "repeat"] {
        let p = data_root.join(format!("corpora/capacity-matched-v1/{batch}/train.jsonl"));
        if !require_or_skip(&p, require)? {
            continue;
        }
        let text = fs::read_to_string(&p).with_context(|| p.display().to_string())?;
        for (idx, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let v: Value = serde_json::from_str(line)?;
            let mech = v["mechanism"].as_str().unwrap_or("unknown");
            let obj = v["object"].as_str().unwrap_or("unknown");
            let limit = v["limit"].as_i64().unwrap_or(1).max(1);
            let obs = v["observations"].as_array().cloned().unwrap_or_default();
            let input = format!(
                "X-02 state-transition trace ({batch}): mechanism={mech} object={obj} limit={limit} actions={}",
                v["actions"]
            );
            let pos = json!({"observations": obs}).to_string();
            let neg = obs.last().and_then(|x| x.as_i64()).map(|last| {
                let mut flipped = obs.clone();
                let alt = (last + 1).rem_euclid(limit + 1);
                if let Some(slot) = flipped.last_mut() {
                    *slot = json!(alt);
                }
                (json!({"observations": flipped}).to_string(), "1bit_state_delta")
            });
            let mut meta = BTreeMap::new();
            meta.insert("batch".into(), batch.into());
            meta.insert("index".into(), idx.to_string());
            meta.insert("mechanism".into(), mech.into());
            out.push(make_record(
                "x02", "X-02", "transition_world", input, pos, neg, "contrastive_pair", meta,
            ));
        }
    }
    Ok(())
}

fn harvest_x13(data_root: &Path, require: bool, out: &mut Vec<ExperienceRecordV0>) -> Result<()> {
    let p = data_root.join("x13-witness-headroom/train.jsonl");
    if !require_or_skip(&p, require)? {
        return Ok(());
    }
    let text = fs::read_to_string(&p).with_context(|| p.display().to_string())?;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line)?;
        let id = v["id"].as_str().unwrap_or("x13");
        let input = format!("X-13 witness-probe params p={} probes={}", v["p"], v["probes"]);
        let slots = v["slots"].as_array().cloned().unwrap_or_default();
        let pos = json!({"slots": slots}).to_string();
        let neg = slots.first().and_then(|x| x.as_i64()).map(|s0| {
            let mut bad = slots.clone();
            bad[0] = json!(s0 + 1);
            (json!({"slots": bad}).to_string(), "1bit_slot_delta")
        });
        let mut meta = BTreeMap::new();
        meta.insert("cluster_id".into(), id.into());
        out.push(make_record(
            "x13", "X-13", "synthesis_ast", input, pos, neg, "contrastive_pair", meta,
        ));
    }
    Ok(())
}

fn harvest_x15(data_root: &Path, require: bool, out: &mut Vec<ExperienceRecordV0>) -> Result<()> {
    let p = data_root.join("x15-development.HzTlviQd/data/train.json");
    if !require_or_skip(&p, require)? {
        return Ok(());
    }
    let groups: Vec<Vec<Value>> = serde_json::from_str(&fs::read_to_string(&p)?)?;
    for (g_idx, grp) in groups.into_iter().enumerate() {
        for (i_idx, item) in grp.into_iter().enumerate() {
            let reachable = item["reachable"].as_bool().unwrap_or(false);
            let case = &item["case"];
            let input = format!(
                "X-15 digraph reachability: vertices={} source={} target={} edges={}",
                case["vertices"], case["source"], case["target"], case["edges"]
            );
            let pos = json!({"reachable": reachable}).to_string();
            let neg = (json!({"reachable": !reachable}).to_string(), "1bit_reachability_flip");
            let mut meta = BTreeMap::new();
            meta.insert("group".into(), g_idx.to_string());
            meta.insert("item".into(), i_idx.to_string());
            out.push(make_record(
                "x15", "X-15", "graph_reachability", input, pos, Some(neg), "contrastive_pair", meta,
            ));
        }
    }
    Ok(())
}

fn harvest_x16(data_root: &Path, require: bool, out: &mut Vec<ExperienceRecordV0>) -> Result<()> {
    let p = data_root.join("x16-dev-v1.vkeDUnZR/data/train-oracle.jsonl");
    if !require_or_skip(&p, require)? {
        return Ok(());
    }
    let text = fs::read_to_string(&p).with_context(|| p.display().to_string())?;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line)?;
        let id = v["id"].as_str().unwrap_or("x16");
        let case = &v["case"];
        let input = format!(
            "X-16 AST synthesis: template={} choices={} public_examples={}",
            case["template"], case["choices"], case["public_examples"]
        );
        let valid_bits = &v["valid_bits"];
        let pos = json!({"valid_bits": valid_bits, "expected": v["expected"]}).to_string();
        let neg = valid_bits.as_array().and_then(|arr| arr.first()).and_then(|b| b.as_str()).map(|bits| {
            let mut chars: Vec<char> = bits.chars().collect();
            if let Some(c0) = chars.first_mut() {
                *c0 = if *c0 == '0' { '1' } else { '0' };
            }
            let flipped: String = chars.into_iter().collect();
            (json!({"invalid_bits": flipped}).to_string(), "1bit_ast_slot_flip")
        });
        let mut meta = BTreeMap::new();
        meta.insert("cluster_id".into(), id.into());
        meta.insert("stratum".into(), v["stratum"].as_str().unwrap_or("").into());
        out.push(make_record(
            "x16", "X-16", "synthesis_ast", input, pos, neg, "contrastive_pair", meta,
        ));
    }
    Ok(())
}

fn flip_ltl_one_bit(ltl: &str) -> Option<String> {
    if let Some(idx) = ltl.find(" F ") {
        let mut s = ltl.to_string();
        s.replace_range(idx..idx + 3, " G ");
        return Some(s);
    }
    if let Some(idx) = ltl.find(" G ") {
        let mut s = ltl.to_string();
        s.replace_range(idx..idx + 3, " F ");
        return Some(s);
    }
    if let Some(idx) = ltl.find("& ") {
        let mut s = ltl.to_string();
        s.replace_range(idx..idx + 2, "| ");
        return Some(s);
    }
    None
}

fn harvest_x25(data_root: &Path, require: bool, out: &mut Vec<ExperienceRecordV0>) -> Result<()> {
    let p = data_root.join("weight-space-renewal-v1/panel-inputs/train.tsv");
    if !require_or_skip(&p, require)? {
        return Ok(());
    }
    let text = fs::read_to_string(&p).with_context(|| p.display().to_string())?;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 3 {
            continue;
        }
        let (id, prose, ltl) = (cols[0].trim(), cols[1].trim(), cols[2].trim());
        let input = format!("X-25 LTL grounding: {prose}");
        let neg = flip_ltl_one_bit(ltl).map(|f| (f, "1bit_ltl_op_flip"));
        let mut meta = BTreeMap::new();
        meta.insert("cluster_id".into(), id.into());
        meta.insert("raw_rule_prose".into(), prose.into());
        out.push(make_record(
            "x25", "X-25", "ltl_temporal", input, ltl.to_string(), neg, "contrastive_pair", meta,
        ));
    }
    Ok(())
}

fn harvest_x32(data_root: &Path, require: bool, out: &mut Vec<ExperienceRecordV0>) -> Result<()> {
    let p = data_root.join("x32-evidence-selection-v1/candidate/train.jsonl");
    if !require_or_skip(&p, require)? {
        return Ok(());
    }
    let text = fs::read_to_string(&p).with_context(|| p.display().to_string())?;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line)?;
        let id = v["id"].as_str().unwrap_or("x32");
        let claim = v["claim"].as_str().unwrap_or("");
        let sents = v["sentences"].as_array().cloned().unwrap_or_default();
        let input = format!("X-32 evidence selection: claim={claim} sentences={}", json!(sents));
        let pos = json!({"claim": claim, "evidence_pool_len": sents.len()}).to_string();
        let mut meta = BTreeMap::new();
        meta.insert("cluster_id".into(), id.into());
        out.push(make_record(
            "x32", "X-32", "evidence_claim", input, pos, None, "verified_positive", meta,
        ));
    }
    Ok(())
}

fn harvest_x38(data_root: &Path, require: bool, out: &mut Vec<ExperienceRecordV0>) -> Result<()> {
    let p = data_root.join("x38-runs/train_examples.json");
    if !require_or_skip(&p, require)? {
        return Ok(());
    }
    let rows: Vec<Value> = serde_json::from_str(&fs::read_to_string(&p)?)?;
    for row in rows {
        let cid = row["cluster_id"].as_u64().unwrap_or(0);
        let stratum = row["stratum"].as_str().unwrap_or("unknown");
        let certified = row["certified"].as_bool().unwrap_or(false);
        let input = format!(
            "X-38 SAT phase-transition solver selection: cluster={cid} stratum={stratum} features={}",
            row["features"]
        );
        let pos = json!({"stratum": stratum, "certified": certified, "utilities": row["utilities"]})
            .to_string();
        let neg = (
            json!({"stratum": stratum, "certified": !certified, "utilities": row["utilities"]})
                .to_string(),
            "1bit_cert_flip",
        );
        let mut meta = BTreeMap::new();
        meta.insert("cluster_id".into(), format!("x38-train-{cid}"));
        meta.insert("stratum".into(), stratum.into());
        out.push(make_record(
            "x38", "X-38", "transition_world", input, pos, Some(neg), "contrastive_pair", meta,
        ));
    }
    Ok(())
}
