use serde_json::{Value, json};
use std::{fs, process::Command};
fn wire(v: &[Value]) -> Vec<u8> {
    v.iter()
        .map(|v| format!("{v}\n"))
        .collect::<String>()
        .into_bytes()
}
#[test]
fn counts_unique_external_only_and_first() {
    let d = std::env::temp_dir().join(format!("violet-attribution-test-{}", std::process::id()));
    fs::create_dir(&d).unwrap();
    let mut oracle = Vec::new();
    let mut predictions = Vec::new();
    let mut grammar = Vec::new();
    for i in 0..16 {
        let id = format!("{i}");
        let case = json!({"choices":[["+","-"],["+","-"],["+","-"]],"ast":{"node":"binary","op":{"slot":2},"left":{"node":"binary","op":{"slot":1},"left":{"node":"binary","op":{"slot":0},"left":{"node":"x"},"right":{"node":"literal","value":1}},"right":{"node":"literal","value":2}},"right":{"node":"literal","value":4}}});
        let exp = (-4..=4)
            .flat_map(|x| (-4..=4).map(move |_| x - 7))
            .collect::<Vec<_>>();
        oracle.push(json!({"id":id,"case":case,"expected":exp}));
        let gp = vec!["000", "001", "010", "011"];
        grammar.push(json!({"id":id,"pool":gp}));
        predictions.push(json!({"id":id,"arm":"grammar-8","pool":["000","001","010","011","100","101","110","111"]}));
        for mix in ["mix-grammar-opendcoder-4x4", "mix-grammar-retrieval-4x4"] {
            predictions.push(
                json!({"id":id,"arm":mix,"pool":["000","001","010","011","100","101","110","111"]}),
            );
            predictions.push(json!({"id":id,"arm":format!("{mix}-unary"),"pool":["111","000","001","010","011","100","101","110"]}));
        }
    }
    for (name, v) in [
        ("oracle", oracle),
        ("pred", predictions),
        ("grammar", grammar),
    ] {
        fs::write(d.join(name), wire(&v)).unwrap()
    }
    let report = d.join("report");
    assert!(
        Command::new(env!("CARGO_BIN_EXE_source-attribution"))
            .args([
                d.join("oracle"),
                d.join("pred"),
                d.join("grammar"),
                report.clone()
            ])
            .status()
            .unwrap()
            .success()
    );
    let r: Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    let m = &r["mixes"]["mix-grammar-opendcoder-4x4"];
    assert_eq!(m["external_only_covered"], 16);
    assert_eq!(m["external_only_selected_public"], 0);
    assert_eq!(m["external_only_selected_unary"], 16);
    assert_eq!(m["grammar_eight_covered"], 16);
    fs::remove_dir_all(d).unwrap()
}
