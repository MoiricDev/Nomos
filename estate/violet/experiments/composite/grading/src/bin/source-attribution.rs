//! Aggregate-only attribution of independently valid masks to frozen proposal sources.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
};
use violet_campaign_verification::domain;
type R<T> = Result<T, String>;
fn read(p: &str) -> R<Vec<u8>> {
    fs::read(p).map_err(|e| e.to_string())
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn rows(p: &str) -> R<Vec<Value>> {
    std::str::from_utf8(&read(p)?)
        .map_err(|e| e.to_string())?
        .lines()
        .map(|s| serde_json::from_str(s).map_err(|e| e.to_string()))
        .collect()
}
fn word<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing {k}"))
}
fn pool(v: &Value) -> R<Vec<String>> {
    let mut set = BTreeSet::new();
    v.get("pool")
        .and_then(Value::as_array)
        .ok_or("missing pool")?
        .iter()
        .map(|x| {
            let s = x.as_str().ok_or("bad mask")?.to_owned();
            if !set.insert(s.clone()) {
                return Err("duplicate mask".into());
            }
            Ok(s)
        })
        .collect()
}
fn run() -> R<()> {
    let a: Vec<_> = env::args().collect();
    if a.len() != 5 {
        return Err(
            "usage: source-attribution ORACLE FROZEN_PREDICTIONS GRAMMAR_FOUR NEW_REPORT".into(),
        );
    }
    let os = rows(&a[1])?;
    let ps = rows(&a[2])?;
    let g4 = rows(&a[3])?;
    if os.len() != 16 {
        return Err("expected 16 roots".into());
    }
    let mut predictions = BTreeMap::new();
    for p in &ps {
        let k = (word(p, "id")?.to_owned(), word(p, "arm")?.to_owned());
        if predictions.insert(k, p).is_some() {
            return Err("duplicate prediction".into());
        }
    }
    let mut grammar = BTreeMap::new();
    for p in &g4 {
        let id = word(p, "id")?.to_owned();
        if grammar.insert(id, p).is_some() {
            return Err("duplicate grammar ID".into());
        }
    }
    if grammar.len() != 16 {
        return Err("grammar-four incomplete".into());
    }
    let mixes = ["mix-grammar-opendcoder-4x4", "mix-grammar-retrieval-4x4"];
    let mut stats = BTreeMap::new();
    for mix in mixes {
        stats.insert(
            mix,
            (
                0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize,
                0usize,
            ),
        );
    }
    let mut ids = BTreeSet::new();
    for o in &os {
        let id = word(o, "id")?;
        if !ids.insert(id.to_owned()) {
            return Err("duplicate oracle ID".into());
        }
        let case = o.get("case").ok_or("case")?;
        let expected = o
            .get("expected")
            .and_then(Value::as_array)
            .ok_or("expected")?
            .iter()
            .map(|v| {
                v.as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or("bad expected".to_string())
            })
            .collect::<R<Vec<_>>>()?;
        if expected.len() != 81 {
            return Err("bad domain".into());
        }
        let gp = pool(grammar.get(id).ok_or("missing grammar-four")?)?;
        if gp.len() != 4 {
            return Err("grammar-four count".into());
        }
        let gset: BTreeSet<_> = gp.iter().cloned().collect();
        let grammar8 = pool(
            predictions
                .get(&(id.to_owned(), "grammar-8".into()))
                .ok_or("missing grammar-8")?,
        )?;
        if !gset.iter().all(|x| grammar8.contains(x)) {
            return Err("grammar-four not within grammar-eight".into());
        }
        let valid = |mask: &str| domain(case, mask).map(|v| v == expected);
        let mut gcov = false;
        for m in &gp {
            gcov |= valid(m)?
        }
        let mut g8cov = false;
        for m in &grammar8 {
            g8cov |= valid(m)?
        }
        let g8first = valid(grammar8.first().ok_or("empty grammar-eight")?)?;
        for mix in mixes {
            let base = pool(
                predictions
                    .get(&(id.to_owned(), mix.into()))
                    .ok_or("mix missing")?,
            )?;
            let unary = pool(
                predictions
                    .get(&(id.to_owned(), format!("{mix}-unary")))
                    .ok_or("unary missing")?,
            )?;
            let bs: BTreeSet<_> = base.iter().cloned().collect();
            let us: BTreeSet<_> = unary.iter().cloned().collect();
            if bs != us || !gset.is_subset(&bs) || base.is_empty() || base.len() > 8 {
                return Err("pool membership mismatch".into());
            }
            let mut ext = false;
            let mut mcov = false;
            for mask in &base {
                let good = valid(mask)?;
                mcov |= good;
                if !gset.contains(mask) && good {
                    ext = true
                }
            }
            let external_only = ext && !gcov;
            let first_public = valid(&base[0])?;
            let first_unary = valid(&unary[0])?;
            let c = stats.get_mut(mix).unwrap();
            c.0 += usize::from(gcov);
            c.1 += usize::from(ext);
            c.2 += usize::from(external_only);
            c.3 += usize::from(external_only && !gset.contains(&base[0]) && first_public);
            c.4 += usize::from(external_only && !gset.contains(&unary[0]) && first_unary);
            c.5 += usize::from(mcov);
            c.6 += usize::from(g8cov);
            c.7 += usize::from(first_public && !g8first);
            c.8 += usize::from(!first_public && g8first);
            c.9 += usize::from(mcov && !g8cov);
            c.10 += usize::from(!mcov && g8cov);
        }
    }
    if !grammar.keys().all(|id| ids.contains(id)) {
        return Err("unknown grammar-four ID".into());
    }
    let result:serde_json::Map<_,_>=stats.into_iter().map(|(k,c)|(k.to_string(),json!({"grammar_four_covered":c.0,"external_exclusive_valid_any":c.1,"external_only_covered":c.2,"external_only_selected_public":c.3,"external_only_selected_unary":c.4,"mix_covered":c.5,"grammar_eight_covered":c.6,"mix_first_rescues_grammar_eight":c.7,"mix_first_losses_grammar_eight":c.8,"mix_coverage_rescues_grammar_eight":c.9,"mix_coverage_losses_grammar_eight":c.10}))).collect();
    let out = json!({"schema":1,"cases":16,"oracle_sha256":hash(&read(&a[1])?),"predictions_sha256":hash(&read(&a[2])?),"grammar_four_sha256":hash(&read(&a[3])?),"mixes":result,"definition":"external-only means a valid mixed-pool mask outside grammar-four and no valid grammar-four mask; shared masks count as grammar"});
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&a[4])
        .map_err(|e| e.to_string())?;
    writeln!(f, "{}", serde_json::to_string_pretty(&out).unwrap()).map_err(|e| e.to_string())?;
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("source-attribution: {e}");
        std::process::exit(1)
    }
}
