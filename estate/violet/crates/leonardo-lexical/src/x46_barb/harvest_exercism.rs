//! Public `/data/violet/wsp-exercism-rust` Rust exercise & 1-bit operator near-miss harvester.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Result, bail};

use super::harvest_audit::{ExperienceRecordV0, sha256_hex};

pub(super) fn mutate_rust_one_bit(code: &str) -> Option<(String, &'static str)> {
    const OPS: [(&str, &str, &str); 7] = [
        (" <= ", " < ", "1bit_rust_cmp_flip"),
        (" < ", " <= ", "1bit_rust_cmp_flip"),
        (" >= ", " > ", "1bit_rust_cmp_flip"),
        (" > ", " >= ", "1bit_rust_cmp_flip"),
        (" == ", " != ", "1bit_rust_eq_flip"),
        (" && ", " || ", "1bit_rust_bool_flip"),
        (" true", " false", "1bit_rust_bool_flip"),
    ];
    for (pat, rep, kind) in OPS {
        if let Some(idx) = code.find(pat) {
            let mut mutated = code.to_string();
            mutated.replace_range(idx..idx + pat.len(), rep);
            return Some((mutated, kind));
        }
    }
    None
}

pub(super) fn harvest_exercism_rust(
    data_root: &Path,
    require: bool,
    out: &mut Vec<ExperienceRecordV0>,
) -> Result<()> {
    let base = data_root.join("wsp-exercism-rust/exercises");
    if !base.exists() {
        if require {
            bail!("missing required Exercism Rust directory: {}", base.display());
        }
        return Ok(());
    }
    for track in ["practice", "concept"] {
        let dir = base.join(track);
        if !dir.is_dir() {
            continue;
        }
        let mut slugs: Vec<_> = fs::read_dir(&dir)?
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.is_dir())
            .collect();
        slugs.sort();
        for ex_dir in slugs {
            let slug = ex_dir.file_name().and_then(|s| s.to_str()).unwrap_or("exercise");
            let instr_p = ex_dir.join(".docs/instructions.md");
            let stub_p = ex_dir.join("src/lib.rs");
            let sol_p = if ex_dir.join(".meta/example.rs").exists() {
                ex_dir.join(".meta/example.rs")
            } else {
                ex_dir.join(".meta/exemplar.rs")
            };
            if !instr_p.exists() || !stub_p.exists() || !sol_p.exists() {
                continue;
            }
            let instr = fs::read_to_string(&instr_p)?;
            let stub = fs::read_to_string(&stub_p)?;
            let gold = fs::read_to_string(&sol_p)?;
            let input = format!("Exercism Rust ({track}/{slug}):\n{instr}\n```rust\n{stub}\n```");
            let p_hash = sha256_hex(input.as_bytes());
            let neg = mutate_rust_one_bit(&gold);
            let label = if neg.is_some() { "contrastive_pair" } else { "verified_positive" };
            let (neg_t, neg_k) = match neg {
                Some((n, k)) => (Some(n), Some(k.to_string())),
                None => (None, None),
            };
            let mut meta = BTreeMap::new();
            meta.insert("task_id".into(), format!("exercism-{track}-{slug}"));
            meta.insert("mechanism".into(), slug.replace('-', "_"));
            let key = format!("exercism|{p_hash}|{gold}");
            out.push(ExperienceRecordV0 {
                record_id: format!("exercism-{}", &sha256_hex(key.as_bytes())[..16]),
                study_origin: "exercism_rust".into(),
                modality: "exercism_rust".into(),
                split: "train".into(),
                prompt_sha256: p_hash,
                input_text: input,
                positive_transition: gold,
                negative_transition: neg_t,
                negative_kind: neg_k,
                verifier_label: label.into(),
                metadata: meta,
            });
        }
    }
    Ok(())
}
