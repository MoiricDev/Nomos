//! Reconstruct public unary features and replay archived fixed-pool selector arithmetic.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, env, fs, io::Write, os::unix::fs::OpenOptionsExt};
use violet_campaign_verification::{domain, evaluate};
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
        .map(|l| serde_json::from_str(l).map_err(|e| e.to_string()))
        .collect()
}
fn text<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing {k}"))
}
#[derive(Clone)]
struct Slot {
    kind: &'static str,
    depth: usize,
    parent: String,
    a: String,
    b: String,
}
fn slots(case: &Value) -> R<Vec<Slot>> {
    fn walk(
        node: &Value,
        depth: usize,
        parent: &str,
        c: &[Value],
        out: &mut [Option<Slot>],
    ) -> R<()> {
        fn add(
            op: &Value,
            kind: &'static str,
            d: usize,
            p: &str,
            c: &[Value],
            out: &mut [Option<Slot>],
        ) -> R<String> {
            if let Some(t) = op.get("fixed").and_then(Value::as_str) {
                return Ok(t.to_string());
            }
            let i = op.get("slot").and_then(Value::as_u64).ok_or("slot")? as usize;
            let a = c.get(i).and_then(Value::as_array).ok_or("choice")?;
            if a.len() != 2 {
                return Err("choice width".into());
            }
            let x = a[0].as_str().ok_or("choice token")?.to_owned();
            let y = a[1].as_str().ok_or("choice token")?.to_owned();
            let mut pair = [x.clone(), y.clone()];
            pair.sort();
            let label = format!("[{},{}]", pair[0], pair[1]);
            let entry = out.get_mut(i).ok_or("slot index")?;
            if entry.is_some() {
                return Err("duplicate slot".into());
            }
            *entry = Some(Slot {
                kind,
                depth: d,
                parent: p.to_owned(),
                a: x,
                b: y,
            });
            Ok(label)
        }
        match text(node, "node")? {
            "x" | "y" | "literal" => Ok(()),
            "value_slot" => {
                add(node, "value", depth, parent, c, out)?;
                Ok(())
            }
            "binary" => {
                let label = add(
                    node.get("op").ok_or("op")?,
                    "arithmetic",
                    depth,
                    parent,
                    c,
                    out,
                )?;
                walk(node.get("left").ok_or("left")?, depth + 1, &label, c, out)?;
                walk(node.get("right").ok_or("right")?, depth + 1, &label, c, out)
            }
            "branch" => {
                let t = node.get("test").ok_or("test")?;
                let label = add(
                    t.get("op").ok_or("op")?,
                    "comparison",
                    depth + 1,
                    "if",
                    c,
                    out,
                )?;
                walk(t.get("left").ok_or("left")?, depth + 2, &label, c, out)?;
                walk(t.get("right").ok_or("right")?, depth + 2, &label, c, out)?;
                walk(node.get("then").ok_or("then")?, depth + 1, "if", c, out)?;
                walk(node.get("else").ok_or("else")?, depth + 1, "if", c, out)
            }
            _ => Err("unknown AST".into()),
        }
    }
    let choices = case
        .get("choices")
        .and_then(Value::as_array)
        .ok_or("choices")?;
    let mut out = vec![None; choices.len()];
    walk(case.get("ast").ok_or("ast")?, 0, "root", choices, &mut out)?;
    out.into_iter()
        .map(|s| s.ok_or("missing slot".into()))
        .collect()
}
fn features(slots: &[Slot], mask: &str) -> R<BTreeMap<String, i64>> {
    if mask.len() != slots.len() || !mask.bytes().all(|c| c == b'0' || c == b'1') {
        return Err("mask".into());
    }
    let mut f = BTreeMap::new();
    for (i, s) in slots.iter().enumerate() {
        let mut c = [s.a.as_str(), s.b.as_str()];
        c.sort();
        let selected = if mask.as_bytes()[i] == b'0' {
            s.a.as_str()
        } else {
            s.b.as_str()
        };
        let spin = if selected == c[0] { -1 } else { 1 };
        let context = format!("{}|{}|{}|{}|{}", s.kind, s.depth, s.parent, c[0], c[1]);
        for key in [
            format!("U|type|{}", s.kind),
            format!("U|depth|{}", s.depth),
            format!("U|parent|{}", s.parent),
            format!("U|choices|{}|{}", c[0], c[1]),
            format!("U|context|{context}"),
        ] {
            *f.entry(key).or_insert(0) += spin;
        }
    }
    f.retain(|_, v| *v != 0);
    Ok(f)
}
fn energy(model: &Value, f: &BTreeMap<String, i64>) -> R<f64> {
    if text(model, "arm")? != "unary" {
        return Err("not unary".into());
    }
    let vocab = model
        .get("vocabulary")
        .and_then(Value::as_object)
        .ok_or("vocab")?;
    let weights = model
        .get("weights")
        .and_then(Value::as_array)
        .ok_or("weights")?;
    let mut e = 0.;
    for (k, v) in f {
        if let Some(i) = vocab.get(k) {
            let index = i.as_u64().ok_or("index")? as usize;
            e += weights.get(index).and_then(Value::as_f64).ok_or("weight")? * (*v as f64)
        }
    }
    if !e.is_finite() {
        return Err("nonfinite energy".into());
    }
    Ok(e)
}
fn run() -> R<()> {
    let a: Vec<_> = env::args().collect();
    if a.len() != 7 {
        return Err("usage: selector-replay ORACLE PREDICTIONS SCORES ORIGINAL_MODEL DIVERSE_MODEL NEW_REPORT".into());
    }
    let os = rows(&a[1])?;
    let ps = rows(&a[2])?;
    let scores = rows(&a[3])?;
    let models = [
        serde_json::from_slice::<Value>(&read(&a[4])?).map_err(|e| e.to_string())?,
        serde_json::from_slice::<Value>(&read(&a[5])?).map_err(|e| e.to_string())?,
    ];
    let arms = [
        "grammar-8-unary-512-original",
        "grammar-8-unary-512-diverse",
    ];
    let mut cases = BTreeMap::new();
    for o in &os {
        if cases.insert(text(o, "id")?.to_owned(), o).is_some() {
            return Err("duplicate oracle".into());
        }
    }
    let mut preds = BTreeMap::new();
    for p in &ps {
        let k = (text(p, "id")?.to_owned(), text(p, "arm")?.to_owned());
        if preds.insert(k, p).is_some() {
            return Err("duplicate prediction".into());
        }
    }
    let losses: Vec<_> = scores
        .iter()
        .filter(|r| r["arms"][arms[0]]["first"] == true && r["arms"][arms[1]]["first"] == false)
        .collect();
    if os.len() != 32 || ps.len() != 64 || scores.len() != 32 || losses.len() != 2 {
        return Err("unexpected diagnostic cohort or loss count".into());
    }
    let mut output = Vec::new();
    for loss in losses {
        let id = text(loss, "id")?;
        let oracle = cases.get(id).ok_or("missing oracle")?;
        let case = oracle.get("case").ok_or("case")?;
        let expected = oracle
            .get("expected")
            .and_then(Value::as_array)
            .ok_or("expected")?
            .iter()
            .map(|v| {
                v.as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or("expected value".to_string())
            })
            .collect::<R<Vec<_>>>()?;
        if expected.len() != 81 {
            return Err("expected domain".into());
        }
        let ss = slots(case)?;
        let choices: Vec<Vec<String>> = arms
            .iter()
            .map(|arm| {
                preds
                    .get(&(id.to_owned(), (*arm).to_owned()))
                    .ok_or("missing prediction")?
                    .get("pool")
                    .and_then(Value::as_array)
                    .ok_or("pool")?
                    .iter()
                    .map(|v| v.as_str().map(str::to_owned).ok_or("mask".to_string()))
                    .collect()
            })
            .collect::<R<_>>()?;
        if choices[0].len() != 8 || choices[1].len() != 8 || {
            let mut a = choices[0].clone();
            let mut b = choices[1].clone();
            a.sort();
            b.sort();
            a != b
        } {
            return Err("pool differs".into());
        }
        let first_original = &choices[0][0];
        let first_diverse = &choices[1][0];
        if domain(case, first_original)? != expected || domain(case, first_diverse)? == expected {
            return Err("label mismatch".into());
        }
        let projection = Sha256::digest(serde_json::to_vec(case).map_err(|e| e.to_string())?);
        let examples = case
            .get("public_examples")
            .and_then(Value::as_array)
            .ok_or("examples")?;
        let mut runs = Vec::new();
        for (index, model) in models.iter().enumerate() {
            let mut ordered = Vec::new();
            for mask in &choices[index] {
                let mut failures = 0;
                for ex in examples {
                    let num = |k| {
                        ex.get(k)
                            .and_then(Value::as_i64)
                            .and_then(|x| i32::try_from(x).ok())
                            .ok_or("bad example".to_string())
                    };
                    failures +=
                        usize::from(evaluate(case, mask, num("x")?, num("y")?)? != num("value")?)
                }
                let en = energy(model, &features(&ss, mask)?)?;
                let mut h = Sha256::new();
                h.update(projection);
                h.update(mask.as_bytes());
                let tie = format!("{:x}", h.finalize());
                ordered.push((failures, en, tie, mask.clone()));
            }
            ordered.sort_by(|x, y| {
                x.0.cmp(&y.0)
                    .then(x.1.total_cmp(&y.1))
                    .then(x.2.cmp(&y.2))
                    .then(x.3.cmp(&y.3))
            });
            if ordered.iter().map(|x| &x.3).ne(choices[index].iter()) {
                return Err("archived ordering disagrees with reconstructed arithmetic".into());
            }
            let good = ordered
                .iter()
                .find(|x| x.3 == *first_original)
                .ok_or("original choice missing")?;
            let bad = ordered
                .iter()
                .find(|x| x.3 == *first_diverse)
                .ok_or("diverse choice missing")?;
            runs.push(json!({"fit":if index==0{"original"}else{"diverse"},"valid_mask_energy":good.1,"invalid_mask_energy":bad.1,"energy_valid_minus_invalid":good.1-bad.1,"valid_public_failures":good.0,"invalid_public_failures":bad.0,"valid_tie_sha256":good.2,"invalid_tie_sha256":bad.2,"valid_pool_rank":ordered.iter().position(|x|x.3==*first_original).unwrap()+1,"invalid_pool_rank":ordered.iter().position(|x|x.3==*first_diverse).unwrap()+1}));
        }
        output.push(json!({"case_id":id,"valid_mask":first_original,"invalid_mask":first_diverse,"valid_features":features(&ss,first_original)?,"invalid_features":features(&ss,first_diverse)?,"fits":runs}));
    }
    let report = json!({"schema":1,"scope":"two development selector losses; independent feature reconstruction and archived unary weight dot products","oracle_sha256":hash(&read(&a[1])?),"predictions_sha256":hash(&read(&a[2])?),"scores_sha256":hash(&read(&a[3])?),"original_model_sha256":hash(&read(&a[4])?),"diverse_model_sha256":hash(&read(&a[5])?),"losses":output});
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&a[6])
        .map_err(|e| e.to_string())?;
    writeln!(f, "{}", serde_json::to_string_pretty(&report).unwrap()).map_err(|e| e.to_string())?;
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("selector-replay: {e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconstructs_public_feature_context_and_dot_product() {
        let case = json!({"choices":[["+","-"],["x","1"]],"ast":{"node":"binary","op":{"slot":0},"left":{"node":"value_slot","slot":1},"right":{"node":"y"}}});
        let slots = slots(&case).unwrap();
        let f = features(&slots, "00").unwrap();
        assert_eq!(f["U|type|arithmetic"], -1);
        assert_eq!(f["U|context|arithmetic|0|root|+|-"], -1);
        assert_eq!(f["U|context|value|1|[+,-]|1|x"], 1);
        let model = json!({"arm":"unary","vocabulary":{"U|type|arithmetic":0,"U|context|value|1|[+,-]|1|x":1},"weights":[0.25,0.75]});
        assert_eq!(energy(&model, &f).unwrap(), 0.5);
        let reversed = features(&slots, "11").unwrap();
        assert_eq!(energy(&model, &reversed).unwrap(), -0.5);
    }
}
