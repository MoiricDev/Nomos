// Aggregate-only independent confirmation audit; no candidate sees this binary or its inputs.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, env, fs, io::Write, os::unix::fs::OpenOptionsExt, path::Path};
use violet_campaign_verification::domain;
type R<T> = Result<T, String>;
fn text<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing {k}"))
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn digest(v: &impl serde::Serialize) -> R<String> {
    Ok(hash(&serde_json::to_vec(v).map_err(|e| e.to_string())?))
}
fn read(p: &Path) -> R<Vec<u8>> {
    fs::read(p).map_err(|e| e.to_string())
}
fn rows(b: &[u8]) -> R<Vec<Value>> {
    std::str::from_utf8(b)
        .map_err(|e| e.to_string())?
        .lines()
        .map(|l| serde_json::from_str(l).map_err(|e| e.to_string()))
        .collect()
}
fn binding(v: &Value) -> R<Vec<u8>> {
    let b = read(Path::new(text(v, "path")?))?;
    if hash(&b) != text(v, "sha256")? {
        return Err("exclusion digest mismatch".into());
    }
    Ok(b)
}
fn shape(case: &Value, bits: &str, projection: bool) -> R<String> {
    fn category(s: &str) -> &str {
        if s == "x" || s == "y" {
            "var"
        } else {
            "literal"
        }
    }
    fn family(s: &str) -> R<&str> {
        match s {
            "+" | "-" => Ok("sum"),
            "*" => Ok("product"),
            "min" | "max" => Ok("extremum"),
            "<" | "<=" | ">" | ">=" => Ok("order"),
            "==" | "!=" => Ok("equality"),
            _ => Err("unknown operator".into()),
        }
    }
    fn op(v: &Value, choices: &[Value], bits: &[u8], project: bool) -> R<String> {
        if let Some(s) = v.get("fixed").and_then(Value::as_str) {
            return Ok(family(s)?.into());
        }
        let i = v
            .get("slot")
            .and_then(Value::as_u64)
            .ok_or("missing slot")? as usize;
        let c = choices
            .get(i)
            .and_then(Value::as_array)
            .ok_or("bad choice")?;
        if c.len() != 2 {
            return Err("bad choice".into());
        }
        let a = c[0].as_str().ok_or("bad token")?;
        let b = c[1].as_str().ok_or("bad token")?;
        if project {
            let mut x = [a, b];
            x.sort();
            Ok(format!("hole:{},{}", x[0], x[1]))
        } else {
            let n = usize::from(*bits.get(i).ok_or("bit missing")?);
            Ok(family(c[n].as_str().ok_or("bad token")?)?.into())
        }
    }
    fn walk(v: &Value, c: &[Value], b: &[u8], p: bool) -> R<String> {
        match text(v, "node")? {
            "x" | "y" => Ok("var".into()),
            "literal" => Ok("literal".into()),
            "value_slot" => {
                let i = v
                    .get("slot")
                    .and_then(Value::as_u64)
                    .ok_or("missing slot")? as usize;
                let a = c
                    .get(i)
                    .and_then(Value::as_array)
                    .ok_or("bad value choice")?;
                if a.len() != 2 {
                    return Err("bad choice".into());
                }
                if p {
                    let mut x = [
                        category(a[0].as_str().ok_or("bad token")?),
                        category(a[1].as_str().ok_or("bad token")?),
                    ];
                    x.sort();
                    Ok(format!("hole:{},{}", x[0], x[1]))
                } else {
                    Ok(category(
                        a[usize::from(*b.get(i).ok_or("missing bit")?)]
                            .as_str()
                            .ok_or("bad token")?,
                    )
                    .into())
                }
            }
            "binary" => {
                let mut x = [
                    walk(v.get("left").ok_or("left")?, c, b, p)?,
                    walk(v.get("right").ok_or("right")?, c, b, p)?,
                ];
                x.sort();
                Ok(format!(
                    "({}|{}|{})",
                    op(v.get("op").ok_or("op")?, c, b, p)?,
                    x[0],
                    x[1]
                ))
            }
            "branch" => {
                let t = v.get("test").ok_or("test")?;
                let mut x = [
                    walk(t.get("left").ok_or("left")?, c, b, p)?,
                    walk(t.get("right").ok_or("right")?, c, b, p)?,
                ];
                let mut y = [
                    walk(v.get("then").ok_or("then")?, c, b, p)?,
                    walk(v.get("else").ok_or("else")?, c, b, p)?,
                ];
                x.sort();
                y.sort();
                Ok(format!(
                    "(if|{}|{}|{}|{}|{})",
                    op(t.get("op").ok_or("op")?, c, b, p)?,
                    x[0],
                    x[1],
                    y[0],
                    y[1]
                ))
            }
            _ => Err("unknown AST".into()),
        }
    }
    let choices = case
        .get("choices")
        .and_then(Value::as_array)
        .ok_or("choices")?;
    if bits.len() != choices.len() || !bits.bytes().all(|b| b == b'0' || b == b'1') {
        return Err("bits".into());
    }
    let bits: Vec<_> = bits.bytes().map(|b| b - b'0').collect();
    walk(case.get("ast").ok_or("ast")?, choices, &bits, projection)
}
fn fresh_family(ast: &Value) -> R<()> {
    fn count(v: &Value) -> (usize, usize) {
        match v {
            Value::Object(m) => {
                let node = m.get("node").and_then(Value::as_str);
                let own = (
                    usize::from(matches!(node, Some("binary" | "branch"))),
                    usize::from(node == Some("branch")),
                );
                m.values().fold(own, |a, v| {
                    let b = count(v);
                    (a.0 + b.0, a.1 + b.1)
                })
            }
            Value::Array(a) => a.iter().fold((0, 0), |n, v| {
                let x = count(v);
                (n.0 + x.0, n.1 + x.1)
            }),
            _ => (0, 0),
        }
    }
    if text(ast, "node")? != "branch"
        || text(ast.get("then").ok_or("then")?, "node")? != "branch"
        || text(ast.get("else").ok_or("else")?, "node")? != "branch"
    {
        return Err("wrong fresh family shape".into());
    }
    let (operators, branches) = count(ast);
    if operators < 11 || branches != 3 {
        return Err("wrong fresh family size".into());
    }
    Ok(())
}
pub fn run_args(a: &[String]) -> R<()> {
    if a.len() != 5 {
        return Err("usage: audit PRIVATE_DIRECTORY FREEZE_JSON FREEZE_SHA256 NEW_REPORT".into());
    }
    let dir = Path::new(&a[1]);
    let frozen = read(Path::new(&a[2]))?;
    if hash(&frozen) != a[3] {
        return Err("freeze digest mismatch".into());
    }
    let d: Value = serde_json::from_slice(&frozen).map_err(|e| e.to_string())?;
    let stamp = rows(&read(&dir.join("freeze.jsonl"))?)?;
    if stamp.len() != 1 || text(&stamp[0], "freeze_sha256")? != a[3] {
        return Err("generation receipt mismatch".into());
    }
    let ex = d.get("exclusions").ok_or("exclusions")?;
    let mut old = [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()];
    let keys = ["root", "projection", "behavior"];
    for (name, count) in [("historical", 640), ("train", 512), ("development", 128)] {
        let bytes = binding(ex.get(name).ok_or("missing exclusion")?)?;
        let list = if name == "historical" {
            serde_json::from_slice::<Value>(&bytes)
                .map_err(|e| e.to_string())?
                .get("identities")
                .and_then(Value::as_array)
                .ok_or("missing identities")?
                .clone()
        } else {
            rows(&bytes)?
        };
        if list.len() != count {
            return Err("wrong exclusion count".into());
        }
        for row in &list {
            for (i, k) in keys.iter().enumerate() {
                if !old[i].insert(text(row, k)?.to_string()) {
                    return Err("duplicate exclusion".into());
                }
            }
        }
    }
    let mut seen = [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()];
    let mut ids = BTreeSet::new();
    let mut files = serde_json::Map::new();
    let mut mask_count = 0;
    for width in 3..=6 {
        let mut inputs = Vec::new();
        for suffix in ["public", "oracle", "identities"] {
            let name = format!("{width}-{suffix}.jsonl");
            let bytes = read(&dir.join(&name))?;
            files.insert(name, json!(hash(&bytes)));
            inputs.push(rows(&bytes)?);
        }
        if inputs.iter().any(|r| r.len() != 22) {
            return Err("wrong stratum size".into());
        }
        for i in 0..22 {
            let (p, o, g) = (&inputs[0][i], &inputs[1][i], &inputs[2][i]);
            let id = text(p, "id")?;
            if !ids.insert(id.to_owned())
                || id != text(o, "id")?
                || id != text(g, "id")?
                || p.as_object().is_none_or(|m| m.len() != 2)
                || p.get("case") != o.get("case")
            {
                return Err("projection mismatch".into());
            }
            let case = p.get("case").ok_or("case")?;
            fresh_family(case.get("ast").ok_or("ast")?)?;
            if case
                .get("choices")
                .and_then(Value::as_array)
                .is_none_or(|c| c.len() != width)
            {
                return Err("wrong width".into());
            }
            let expected: Vec<i32> = o
                .get("expected")
                .and_then(Value::as_array)
                .ok_or("expected")?
                .iter()
                .map(|x| {
                    x.as_i64()
                        .and_then(|n| i32::try_from(n).ok())
                        .ok_or("bad expected".to_string())
                })
                .collect::<R<_>>()?;
            if expected.len() != 81 {
                return Err("bad expected length".into());
            }
            let original = text(o, "original_bits")?;
            let mut valid = Vec::new();
            let mut tables = BTreeSet::new();
            for mask in 0..(1usize << width) {
                let bit = format!("{mask:0width$b}");
                let table = domain(case, &bit)?;
                if table == expected {
                    valid.push(bit)
                }
                tables.insert(table);
                mask_count += 1;
            }
            let supplied = o
                .get("valid_bits")
                .and_then(Value::as_array)
                .ok_or("valid_bits")?
                .iter()
                .map(|x| x.as_str().map(str::to_owned).ok_or("bad bit".to_string()))
                .collect::<R<Vec<_>>>()?;
            if supplied != valid || !valid.iter().any(|x| x == original) {
                return Err("independent truth mismatch".into());
            }
            let computed = [
                digest(&shape(case, original, false)?)?,
                digest(&shape(case, original, true)?)?,
                digest(&tables)?,
            ];
            for j in 0..3 {
                if text(g, keys[j])? != computed[j]
                    || old[j].contains(&computed[j])
                    || !seen[j].insert(computed[j].clone())
                {
                    return Err(format!("{} identity collision or mismatch", keys[j]));
                }
            }
            if text(o, "group")? != computed[0] {
                return Err("root group mismatch".into());
            }
        }
    }
    let report = json!({"schema":1,"freeze_sha256":a[3],"cases":ids.len(),"counts_by_width":{"3":22,"4":22,"5":22,"6":22},"evaluated_masks":mask_count,"all_81_points":true,"identity_and_projection_mismatches":0,"exclusion_collisions":0,"files_sha256":files,"scope":"independent semantic and projection audit; candidate isolation not assessed"});
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&a[4])
        .map_err(|e| e.to_string())?;
    writeln!(
        f,
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
fn main() {
    if let Err(e) = run_args(&env::args().collect::<Vec<_>>()) {
        eprintln!("audit: {e}");
        std::process::exit(1)
    }
}
