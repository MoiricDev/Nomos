use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{env, fs, io::Write, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 { return Err("usage: rust-tune-fixtures TRANSFER_ROOT OUTPUT_NEW_DIR".into()); }
    let root = Path::new(&args[1]);
    let out = Path::new(&args[2]);
    fs::create_dir(out)?; // Refuse to overwrite frozen fixtures.
    fs::create_dir(out.join("grader"))?;
    let mut cases = Vec::new();
    for line in fs::read_to_string(root.join("grader/humanevalfix.jsonl"))?.lines() {
        let row: Value = serde_json::from_str(line)?;
        let path = row["case"].as_str().ok_or("missing path")?;
        let bytes = fs::read(path)?;
        let got = format!("{:x}", Sha256::digest(&bytes));
        if got != row["case_sha256"].as_str().ok_or("missing hash")? { return Err("upstream hash mismatch".into()); }
        let task: Value = serde_json::from_slice(&bytes)?;
        let id = task["original_id"].as_str().ok_or("missing id")?;
        let reference = task["reference"].as_str().ok_or("missing reference")?;
        let mut offset = 0usize;
        let mut in_comment = false;
        let mut found = None;
        for line in reference.split_inclusive('\n') {
            let trim = line.trim();
            if trim.contains("/*") { in_comment = true; }
            if !in_comment && !trim.contains("//") && !trim.contains('"') && !trim.contains('\'') {
                for (pos, _) in line.char_indices() {
                    for (op, pair) in [(" == ", ["==", "!="]), (" != ", ["==", "!="]), (" + ", ["+", "-"]), (" - ", ["+", "-"])] {
                        if line[pos..].starts_with(op) {
                            found = Some((offset + pos + 1, op.trim(), pair));
                            break;
                        }
                    }
                    if found.is_some() { break; }
                }
            }
            if trim.contains("*/") { in_comment = false; }
            if found.is_some() { break; }
            offset += line.len();
        }
        let Some((pos, target, pair)) = found else { continue };
        let rank = format!("{:x}", Sha256::digest(format!("violet-rust-tune-v1:{id}").as_bytes()));
        let public = json!({"id": id, "prefix": format!("{}{}", task["prefix"].as_str().unwrap(), &reference[..pos]), "suffix": &reference[pos+target.len()..], "choices": pair});
        let private = json!({"id": id, "target": target, "task": task, "position": pos});
        cases.push((rank, public, private));
    }
    cases.sort_by(|a,b| a.0.cmp(&b.0));
    let ntrain = cases.len()*2/3;
    let mut train = fs::File::create(out.join("train.jsonl"))?;
    let mut held = fs::File::create(out.join("heldout.jsonl"))?;
    let mut key = fs::File::create(out.join("grader/key.jsonl"))?;
    for (i, (rank, mut public, private)) in cases.into_iter().enumerate() {
        if i < ntrain {
            public["target"] = private["target"].clone();
            writeln!(train, "{public}")?;
        } else {
            writeln!(held, "{public}")?;
            writeln!(key, "{}", json!({"rank": rank, "case": private}))?;
        }
    }
    Ok(())
}
