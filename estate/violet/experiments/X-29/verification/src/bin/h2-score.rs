use serde_json::{Value, json};
use std::{collections::BTreeMap, env, fs};
fn main() {
    let a: Vec<String> = env::args().collect();
    assert_eq!(a.len(), 3, "private-selection predictions-jsonl");
    let private: Value = serde_json::from_slice(&fs::read(&a[1]).unwrap()).unwrap();
    let selected = private["selected"]["development"].as_array().unwrap();
    let pred: Vec<Value> = fs::read_to_string(&a[2])
        .unwrap()
        .lines()
        .map(|x| serde_json::from_str(x).unwrap())
        .collect();
    let byid: BTreeMap<&str, &Value> = pred
        .iter()
        .map(|x| (x["id"].as_str().unwrap(), x))
        .collect();
    assert_eq!(byid.len(), pred.len(), "duplicate IDs");
    for id in byid.keys() {
        assert!((0..selected.len()).any(|i| *id == format!("dev-{i:03}")), "unknown ID");
    }
    let mut arms = serde_json::Map::new();
    let choices:Vec<&str> = if pred.first().is_some_and(|x|x.get("response").is_some()) {vec!["response"]} else if pred.first().is_some_and(|x|x.get("direct").is_some()) {vec!["direct"]} else {vec!["causal", "association", "prior"]};
    for arm in choices {
        let mut n = 0;
        let mut correct = 0;
        let mut invalid = 0;
        let mut missing = 0;
        let mut yes = 0; let mut no = 0; let mut gold_yes = 0;
        let mut by_rung: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for (i, key) in selected.iter().enumerate() {
            let id = format!("dev-{i:03}");
            let result = byid.get(id.as_str());
            if result.is_none() { missing += 1; }
            let raw = result.and_then(|r| r[arm].as_str()).unwrap_or("");
            let normalized = raw.trim().to_lowercase();
            let got = if arm == "response" { normalized.as_str() } else { raw };
            let truth = key["answer"].as_str().unwrap();
            if got == "yes" {yes+=1;} if got=="no" {no+=1;} if truth=="yes" {gold_yes+=1;}
            let rung = key["rung"].as_str().unwrap().to_owned();
            let val = by_rung.entry(rung).or_default();
            val.1 += 1;
            n += 1;
            if got == truth {
                correct += 1;
                val.0 += 1;
            } else if got != "yes" && got != "no" {
                invalid += 1;
            }
        }
        arms.insert(
            arm.into(),
            json!({"scored":n,"correct":correct,"invalid":invalid,"missing":missing,"rungs":by_rung,"yes_predictions":yes,"no_predictions":no,"gold_yes":gold_yes}),
        );
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({"dataset":"development-only","arms":arms})).unwrap()
    );
}
