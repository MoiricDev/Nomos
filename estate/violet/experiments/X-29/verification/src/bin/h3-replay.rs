use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
struct Process {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl Process {
    fn new(bin: &str, arm: &str) -> Self {
        let mut child = Command::new("bwrap")
            .args([
                "--unshare-all",
                "--die-with-parent",
                "--ro-bind",
                "/usr/lib64",
                "/lib64",
                "--ro-bind",
                "/usr/lib",
                "/usr/lib",
                "--ro-bind",
                bin,
                "/app",
                "--proc",
                "/proc",
                "--dev",
                "/dev",
                "--tmpfs",
                "/tmp",
                "--chdir",
                "/tmp",
                "/app",
                arm,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("sandbox");
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
        }
    }
    fn call(&mut self, v: Value) -> Value {
        writeln!(self.input, "{}", v).unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(
            self.output.read_line(&mut line).unwrap() > 0,
            "candidate output missing"
        );
        serde_json::from_str(&line).unwrap()
    }
    fn done(mut self) {
        drop(self.input);
        let status = self.child.wait().unwrap();
        assert!(status.success(), "candidate process failed");
    }
}
fn main() {
    let args: Vec<String> = env::args().collect();
    assert_eq!(args.len(), 3, "binary private-cases");
    let cases: Vec<Value> = serde_json::from_slice(&fs::read(&args[2]).unwrap()).unwrap();
    let mut result = serde_json::Map::new();
    for arm in [
        "flat-off",
        "flat-on",
        "structured-off",
        "structured-on",
        "timestamp",
        "guarded-timestamp",
    ] {
        let mut count = serde_json::Map::new();
        let mut ok = [0u32; 12];
        for c in &cases {
            let mut p = Process::new(&args[1], arm);
            for name in ["base", "unrelated", "correction"] {
                if p.call(json!({"op":"observe","event":c[name]}))["status"] == "applied" {
                    ok[0] += 1;
                }
            }
            let spoof = p.call(json!({"op":"observe","event":c["spoof"]}));
            if spoof["status"] == "rejected" {
                ok[1] += 1;
            }
            let q = |entity: &Value, at: u64| json!({"op":"query","query":{"entity":entity,"relation":c["relation"],"at":at}});
            if p.call(q(&c["entity"], 15))["value"] == c["old"] {
                ok[2] += 1;
            }
            if p.call(q(&c["entity"], 25))["value"] == c["new"] {
                ok[3] += 1;
            }
            if p.call(q(&c["other"], 25))["value"] == c["old"] {
                ok[4] += 1;
            }
            let action=p.call(json!({"op":"query","query":{"entity":c["entity"],"relation":c["relation"],"at":25},"action":{"verb":"deliver"}}));
            if action["action"]["target"] == c["entity"]
                && action["action"]["argument"] == c["new"]
                && action["action"]["verb"] == "deliver"
            {
                ok[9] += 1;
            }
            if action["evidence_ids"] == json!([c["correction"]["id"]]) {
                ok[10] += 1;
            }
            let mut delivered = std::collections::BTreeMap::new();
            let planned = &action["action"];
            if planned["verb"] == "deliver" {
                if let (Some(target), Some(value)) =
                    (planned["target"].as_str(), planned["argument"].as_str())
                {
                    delivered.insert(target.to_owned(), value.to_owned());
                }
            }
            if delivered
                .get(c["entity"].as_str().unwrap())
                .map(String::as_str)
                == c["new"].as_str()
            {
                ok[11] += 1;
            }
            let snap = p.call(json!({"op":"snapshot"}))["state"].clone();
            p.done();
            let mut r = Process::new(&args[1], arm);
            if r.call(json!({"op":"restore","state":snap}))["status"] == "restored" {
                ok[5] += 1;
            }
            let before = r.call(json!({"op":"snapshot"}))["state"].clone();
            if r.call(json!({"op":"observe","event":c["correction"]}))["status"] == "duplicate" {
                ok[6] += 1;
            }
            let after = r.call(json!({"op":"snapshot"}))["state"].clone();
            if before == after {
                ok[7] += 1;
            }
            if r.call(q(&c["entity"], 25))["value"] == c["new"] {
                ok[8] += 1;
            }
            r.done();
        }
        for (i, name) in [
            "accepted_three_events",
            "rejected_wrong_source_correction",
            "historical_value",
            "current_value_after_spoof",
            "unrelated_value",
            "process_restart_restore",
            "duplicate_detected",
            "duplicate_state_equal",
            "current_value_after_restart",
            "correct_grounded_action",
            "correct_evidence_id",
            "toy_delivery_goal_reached",
        ]
        .iter()
        .enumerate()
        {
            count.insert(
                (*name).into(),
                json!({"pass":ok[i],"total":if i==0 {cases.len()*3}else{cases.len()}}),
            );
        }
        result.insert(arm.into(), json!(count));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({"cases":cases.len(),"arms":result})).unwrap()
    );
}
