use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, process::Command};
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn write(p: &std::path::Path, v: &Value) {
    fs::write(p, serde_json::to_vec(v).unwrap()).unwrap()
}
fn jsonl(rows: &[Value]) -> Vec<u8> {
    rows.iter()
        .map(|v| format!("{v}\n"))
        .collect::<String>()
        .into_bytes()
}
#[test]
fn synthetic_confirmation_replays_and_rejects_tampering() {
    let dir = std::env::temp_dir().join(format!("violet-outcome-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut all = Vec::new();
    let mut predictions = Vec::new();
    let mut filehash = serde_json::Map::new();
    for width in 3..=6 {
        let mut block = Vec::new();
        for i in 0..22 {
            let id = format!("{width}-{i}");
            let mut ast = json!({"node":"x"});
            for j in 0..width {
                ast = json!({"node":"binary","op":{"slot":j},"left":ast,"right":{"node":"literal","value":1}})
            }
            let case =
                json!({"ast":ast,"choices":(0..width).map(|_|vec!["+","-"]).collect::<Vec<_>>()});
            let expected = (-4..=4)
                .flat_map(|x| (-4..=4).map(move |_| x + width as i32))
                .collect::<Vec<_>>();
            block.push(json!({"id":id,"group":id,"case":case,"expected":expected}));
            for arm in ["candidate", "local", "luna-low"] {
                let mask = if arm == "candidate" {
                    "0".repeat(width)
                } else {
                    "1".repeat(width)
                };
                predictions.push(json!({"id":id,"arm":arm,"pool":[mask],"elapsed_ms":1}));
            }
        }
        let name = format!("{width}-oracle.jsonl");
        let data = jsonl(&block);
        fs::write(dir.join(&name), &data).unwrap();
        filehash.insert(name, json!(hash(&data)));
        all.extend(block)
    }
    let oracle = dir.join("oracle");
    let pred = dir.join("pred");
    let policy = dir.join("policy");
    let scored = dir.join("scored");
    let summary = dir.join("summary");
    fs::write(&oracle, jsonl(&all)).unwrap();
    fs::write(&pred, jsonl(&predictions)).unwrap();
    write(
        &policy,
        &json!({"candidate":{"max_pool":8,"deadline_ms":5000},"local":{"max_pool":8,"deadline_ms":5000},"luna-low":{"max_pool":1}}),
    );
    let status = Command::new(env!("CARGO_BIN_EXE_composite-grading"))
        .args([
            oracle.to_str().unwrap(),
            pred.to_str().unwrap(),
            scored.to_str().unwrap(),
            summary.to_str().unwrap(),
            "candidate",
            "local",
            "luna-low",
            "--policy",
            policy.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let bindings = dir.join("bindings");
    write(
        &bindings,
        &json!({"oracle_sha256":hash(&fs::read(&oracle).unwrap()),"predictions_sha256":hash(&fs::read(&pred).unwrap()),"policy_sha256":hash(&fs::read(&policy).unwrap())}),
    );
    let graded = dir.join("graded");
    write(
        &graded,
        &json!({"scores":scored,"scores_sha256":hash(&fs::read(&scored).unwrap()),"summary":summary,"summary_sha256":hash(&fs::read(&summary).unwrap())}),
    );
    let freeze = dir.join("freeze");
    write(
        &freeze,
        &json!({"schema":"violet/composite-confirmation-freeze/v1","decision":"advance","chosen_arm":"candidate","controls":[{"arm":"local"},{"arm":"luna-low"}]}),
    );
    let fsha = hash(&fs::read(&freeze).unwrap());
    let audit = dir.join("audit");
    write(
        &audit,
        &json!({"freeze_sha256":fsha,"cases":88,"identity_and_projection_mismatches":0,"exclusion_collisions":0,"all_81_points":true,"files_sha256":filehash}),
    );
    let asha = hash(&fs::read(&audit).unwrap());
    let report = dir.join("report");
    let execute = |report: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_verify-outcome"))
            .args([
                "confirmation",
                freeze.to_str().unwrap(),
                &fsha,
                oracle.to_str().unwrap(),
                pred.to_str().unwrap(),
                policy.to_str().unwrap(),
                bindings.to_str().unwrap(),
                graded.to_str().unwrap(),
                audit.to_str().unwrap(),
                &asha,
                dir.to_str().unwrap(),
                report.to_str().unwrap(),
            ])
            .status()
            .unwrap()
    };
    assert!(execute(&report).success());
    let r: Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_eq!(r["claims"]["all_required"], true);
    assert_eq!(r["claims"]["luna"]["passes_both"], true);
    fs::write(dir.join("3-oracle.jsonl"), b"tampered").unwrap();
    assert!(!execute(&dir.join("bad-report")).success());
    fs::remove_dir_all(dir).unwrap();
}
