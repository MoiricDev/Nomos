#![forbid(unsafe_code)]
#[path = "x53-donor/rows.rs"]
mod rows;
use clap::Parser;
use rows::*;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs,
    io::Write,
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
fn gather(source: &Path, split: Split) -> Result<Vec<Value>> {
    let dir = source.join(split.name());
    let mut files: Vec<_> = fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.starts_with("dialogues_") && x.ends_with(".json"))
        })
        .collect();
    files.sort();
    let mut out = Vec::new();
    for p in files {
        let v: Value = serde_json::from_slice(&fs::read(p)?)?;
        out.extend(
            v.as_array()
                .ok_or("dialogues file must be array")?
                .iter()
                .cloned(),
        );
    }
    Ok(out)
}
fn write_json<T: Serialize>(w: &mut fs::File, x: &T) -> Result<()> {
    serde_json::to_writer(&mut *w, x)?;
    w.write_all(b"\n")?;
    Ok(())
}
fn run(a: Args) -> Result<()> {
    if a.per_service == 0 {
        return Err("--per-service must be positive".into());
    }
    if a.include_rare && !matches!(a.split, Split::Train) {
        return Err("--include-rare is valid only for Train".into());
    }
    if a.output.exists() {
        return Err("--output must be a new directory".into());
    }
    let schema = a.source.join(a.split.name()).join("schema.json");
    let _: Value = serde_json::from_slice(
        &fs::read(&schema).map_err(|e| format!("read {}: {e}", schema.display()))?,
    )?;
    let ds = gather(&a.source, a.split)?;
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut majority_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut rare_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut rows = Vec::new();
    for d in &ds {
        if let Some((b, r, t)) = dialogue_rows(d, a.split.name())? {
            if !ids.insert(t.dialogue.clone()) {
                return Err(format!("duplicate dialogue id {}", t.dialogue).into());
            }
            let rare = t.result_count == 0
                || t.barb_3_has_results == Some(false)
                || !t.goal_1_active
                || t.goal_3_active == Some(false);
            let c = if a.include_rare && rare {
                &mut rare_counts
            } else {
                &mut majority_counts
            };
            let n = c.entry(t.service.clone()).or_default();
            if (a.include_rare && rare) || *n < a.per_service {
                *n += 1;
                *counts.entry(t.service.clone()).or_default() += 1;
                rows.push((b, r, t));
            }
        }
    }
    fs::create_dir(&a.output)?;
    let mut b = fs::File::create(a.output.join("barb.jsonl"))?;
    let mut r = fs::File::create(a.output.join("rohobaum.jsonl"))?;
    let mut tr = fs::File::create(a.output.join("trace.jsonl"))?;
    for (x, y, z) in &rows {
        write_json(&mut b, x)?;
        write_json(&mut r, y)?;
        write_json(&mut tr, z)?
    }
    let mut classes = serde_json::json!({
        "barb_h1": {"returned_results":0,"returned_no_results":0},
        "barb_h3": {"returned_results":0,"returned_no_results":0,"unavailable":0},
        "rohobaum_h1": {"active":0,"inactive":0},
        "rohobaum_h3": {"active":0,"inactive":0,"unavailable":0}
    });
    for (_, _, t) in &rows {
        bump(
            &mut classes,
            "barb_h1",
            if t.result_count > 0 {
                "returned_results"
            } else {
                "returned_no_results"
            },
        );
        bump(
            &mut classes,
            "barb_h3",
            match t.barb_3_has_results {
                Some(true) => "returned_results",
                Some(false) => "returned_no_results",
                None => "unavailable",
            },
        );
        bump(
            &mut classes,
            "rohobaum_h1",
            if t.goal_1_active {
                "active"
            } else {
                "inactive"
            },
        );
        bump(
            &mut classes,
            "rohobaum_h3",
            match t.goal_3_active {
                Some(true) => "active",
                Some(false) => "inactive",
                None => "unavailable",
            },
        );
    }
    let audit = serde_json::json!({"split":a.split.name(),"dialogues_seen":ds.len(),"pairs":rows.len(),"per_service_quota":a.per_service,"include_rare":a.include_rare,"service_counts":counts,"majority_counts":majority_counts,"rare_counts":rare_counts,"horizon_class_counts":classes,"dialogue_ids":ids,"trace_scope":"local grading only; do not package for cloud"});
    fs::write(
        a.output.join("audit.json"),
        serde_json::to_vec_pretty(&audit)?,
    )?;
    Ok(())
}
fn bump(v: &mut Value, horizon: &str, class: &str) {
    let x = &mut v[horizon][class];
    *x = Value::from(x.as_u64().unwrap_or(0) + 1);
}
fn main() -> Result<()> {
    run(Args::parse())
}
