use serde_json::{Value, json};
use std::{collections::BTreeMap, env, fs, path::Path};
fn read(path: &str) -> Value {
    serde_json::from_slice(&fs::read(path).expect("read JSON")).expect("valid JSON")
}
fn lines(path: &str) -> Vec<Value> {
    fs::read_to_string(path)
        .expect("read JSONL")
        .lines()
        .map(|s| serde_json::from_str(s).expect("valid JSONL"))
        .collect()
}
fn n(x: &Value) -> f64 {
    x.as_f64().expect("number")
}
fn id(x: &Value) -> &str {
    x["id"].as_str().expect("id")
}
fn mse(x: &Value, y: &Value) -> f64 {
    let a = x.as_array().expect("vector");
    let b = y.as_array().expect("target");
    assert_eq!(a.len(), b.len());
    assert!(!a.is_empty());
    a.iter()
        .zip(b)
        .map(|(v, t)| (n(v) - n(t)).powi(2))
        .sum::<f64>()
        / a.len() as f64
}
fn forecast(pred: &str, reference: &str) -> Value {
    let p = lines(pred);
    let r = lines(reference);
    let m: BTreeMap<&str, &Value> = r.iter().map(|x| (id(x), x)).collect();
    assert_eq!(m.len(), r.len());
    assert_eq!(p.len(), m.len());
    let mut rows = Vec::new();
    for x in &p {
        let y = m.get(id(x)).expect("missing target id");
        let target = &y["targets"][1];
        let native = mse(&x["controls"]["native"][1], target);
        let persistence = mse(&x["controls"]["persistence"][1], target);
        let plans = x["plans"].as_array().unwrap();
        let ids = x["candidate_ids"].as_array().unwrap();
        assert_eq!(plans.len(), ids.len());
        let distances: Vec<f64> = plans.iter().map(|v| mse(&v[1], target)).collect();
        let rank = 1 + distances.iter().filter(|v| **v < native).count();
        let own = ids
            .iter()
            .position(|v| v.as_str() == Some(id(x)))
            .expect("own plan id");
        let own_difference = (distances[own] - native).abs();
        rows.push(json!({"id":id(x),"native":native,"persistence":persistence,"own_plan_rank_strict":rank,"own_plan_difference":own_difference}));
    }
    let count = rows.len() as f64;
    json!({"cases":rows.len(),"native_mean":rows.iter().map(|x|n(&x["native"])).sum::<f64>()/count,"persistence_mean":rows.iter().map(|x|n(&x["persistence"])).sum::<f64>()/count,"wins":rows.iter().filter(|x|n(&x["native"])<n(&x["persistence"])).count(),"own_plan_first_strict":rows.iter().filter(|x|x["own_plan_rank_strict"]==1).count(),"rows":rows})
}
fn valid(puzzle: &Value, colors: &Value) -> bool {
    let Some(cs) = colors.as_array() else {
        return false;
    };
    let Some(count) = puzzle["node_count"].as_u64() else {
        return false;
    };
    let Some(limit) = puzzle["color_count"].as_u64() else {
        return false;
    };
    if cs.len() != count as usize || cs.iter().any(|v| v.as_u64().is_none_or(|z| z >= limit)) {
        return false;
    }
    puzzle["edges"].as_array().unwrap().iter().all(|e| {
        let a = e[0].as_u64().unwrap() as usize;
        let b = e[1].as_u64().unwrap() as usize;
        a < cs.len() && b < cs.len() && cs[a] != cs[b]
    })
}
fn cram(pred: &str, pairs: &str, keys: &str) -> Value {
    let p = read(pred);
    let pairs = lines(pairs);
    let keys = lines(keys);
    let ids = p["ids"].as_array().unwrap();
    assert_eq!(ids.len(), pairs.len());
    assert_eq!(pairs.len(), keys.len());
    let mut rows = Vec::new();
    for (i, ((pair, key), pid)) in pairs.iter().zip(&keys).zip(ids).enumerate() {
        assert_eq!(id(pair), id(key));
        assert_eq!(pid.as_str().unwrap(), id(key));
        let case = &pair["case"];
        let c = key["choice"].as_u64().unwrap() as usize;
        assert!(c < 2);
        assert_eq!(case["options"][c], key["good"]);
        assert_eq!(case["options"][1 - c], key["broken"]);
        let puzzle = &case["puzzle"];
        let good = valid(puzzle, &key["good"]["colors"]);
        let broken = valid(puzzle, &key["broken"]["colors"]);
        assert!(good && !broken);
        let mut arms = serde_json::Map::new();
        for arm in ["baseline", "half", "zero", "restore"] {
            let e = &p["arms"][arm]["energies"];
            let a = n(&e[2 * i]);
            let b = n(&e[2 * i + 1]);
            let chosen = usize::from(b < a);
            arms.insert(arm.into(),json!({"strict_correct":if c==0 {a<b}else{b<a},"tie":a==b,"choice_correct":chosen==c}));
        }
        rows.push(json!({"id":id(key),"arms":arms}));
    }
    json!({"pairs":rows.len(),"rows":rows})
}
fn ebr(pred: &str, cases: &str) -> Value {
    let p = read(pred);
    let cases = lines(cases);
    let ids = p["ids"].as_array().unwrap();
    assert_eq!(ids.len(), cases.len());
    let mut rows = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        assert_eq!(ids[i].as_str().unwrap(), id(case));
        let mut arms = serde_json::Map::new();
        for arm in ["baseline", "half", "zero"] {
            let mut depth = serde_json::Map::new();
            for d in ["1", "2"] {
                let tokens = p["arms"][arm]["rows"][i]["depths"][d]["argmax"]
                    .as_array()
                    .unwrap();
                let colors: Vec<Value> = tokens
                    .iter()
                    .take(8)
                    .map(|x| {
                        x.as_u64()
                            .filter(|z| (3..=5).contains(z))
                            .map(|z| json!(z - 3))
                            .unwrap_or(Value::Null)
                    })
                    .collect();
                depth.insert(d.into(), json!(valid(&case["case"], &json!(colors))));
            }
            arms.insert(arm.into(), json!(depth));
        }
        rows.push(json!({"id":id(case),"valid_colorings":arms}));
    }
    json!({"cases":rows.len(),"rows":rows})
}
fn main() {
    let a: Vec<String> = env::args().collect();
    assert_eq!(a.len(), 8, "forecast targets cram pairs keys ebr cases");
    for x in &a[1..] {
        assert!(Path::new(x).is_file());
    }
    let out = json!({"forecast":forecast(&a[1],&a[2]),"cram":cram(&a[3],&a[4],&a[5]),"ebr":ebr(&a[6],&a[7])});
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
