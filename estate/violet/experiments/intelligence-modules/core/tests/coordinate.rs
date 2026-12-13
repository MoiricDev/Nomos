use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn fixture(dir: &Path) -> (Value, std::path::PathBuf) {
    // The arithmetic evaluator can use a caller-supplied example. The model stand-ins cannot.
    let script = dir.join("endpoint.py");
    fs::write(
        &script,
        r#"
import json, operator, sys
from pathlib import Path
name, incoming, output = sys.argv[1:]
rows = [json.loads(line) for line in Path(incoming).read_text().splitlines()]
out = Path(output)
out.mkdir()
if name == "public-arithmetic":
    ops = {"+": operator.add, "-": operator.sub}
    answers = [{"id": r["case"]["id"], "verdicts":
                [{"candidate": c, "passed": ops[c](2, 3) == 5} for c in r["candidates"]]}
               for r in rows]
    target = "verdicts.jsonl"
else:
    answers = [{"id": r["id"], "prediction": {"kind": "rust_operator_prediction",
                "operator": "+" if name.startswith("qwen") else "-"}} for r in rows]
    target = "predictions.jsonl"
(out / target).write_text("".join(json.dumps(r) + "\n" for r in reversed(answers)))
"#,
    )
    .unwrap();
    let endpoint = |name: &str| json!({"name":name,"command":["python3","-B",script]});
    let plan = json!({"proposer":endpoint("qwen-coder-instruct"),
        "reviewer":endpoint("opendcoder-rust-operator"),"evidence":endpoint("public-arithmetic")});
    let input = dir.join("cases.jsonl");
    fs::write(&input, "{\"id\":\"add\",\"case\":{\"kind\":\"rust_operator_case\",\"prefix\":\"x \",\"suffix\":\" y\",\"choices\":[\"+\",\"-\"]}}\n").unwrap();
    (plan, input)
}

#[test]
fn an_external_check_can_resolve_an_open_case_without_passing_the_answer_to_either_model() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (mut plan, input) = fixture(dir);
    let plan_file = dir.join("plan.json");
    for with_evidence in [true, false] {
        if !with_evidence {
            plan.as_object_mut().unwrap().remove("evidence");
        }
        fs::write(&plan_file, plan.to_string()).unwrap();
        let attempt = dir.join(if with_evidence { "checked" } else { "open" });
        let run = Command::new(env!("CARGO_BIN_EXE_violet-modules"))
            .arg("coordinate")
            .arg(&plan_file)
            .arg(&input)
            .arg(&attempt)
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let row: Value =
            serde_json::from_slice(&fs::read(attempt.join("decisions.jsonl")).unwrap()).unwrap();
        assert_eq!(row["id"], "add");
        if with_evidence {
            assert_eq!(row["status"], "accepted");
            assert_eq!(row["decision"], "+");
            assert_eq!(row["origin"]["kind"], "supplied_test");
            assert_eq!(row["origin"]["evaluator"], "public-arithmetic");
        } else {
            assert_eq!(row["status"], "open");
            assert_eq!(row["reason"], "awaiting_evidence");
        }
        let requests: Value =
            serde_json::from_slice(&fs::read(attempt.join("evidence-requests.jsonl")).unwrap())
                .unwrap();
        assert_eq!(requests["candidates"], json!(["+", "-"]));
        let events = fs::read_to_string(attempt.join("events.jsonl")).unwrap();
        assert_eq!(events.lines().count(), if with_evidence { 6 } else { 5 });
    }
}
