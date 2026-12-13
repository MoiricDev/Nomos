#![forbid(unsafe_code)]
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

#[path = "x50-semantic-cases/cases/mod.rs"]
mod cases;
use cases::{CLARIFY, CORRECTION, PROSE, RECALL};
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn is_git_revision(revision: &str) -> bool {
    revision.len() == 40 && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
}
fn variant(kind: &str, turns: Vec<String>) -> Value {
    json!({"kind":kind,"turns":turns})
}
fn formal_op(index: usize, changed: bool) -> &'static str {
    match (index <= 4, changed) {
        (true, false) => "<=",
        (true, true) => "<",
        (false, false) => ">=",
        (false, true) => ">",
    }
}
fn formal_prompt(n: usize, index: usize, changed: bool, para: bool) -> String {
    let op = formal_op(index, changed);
    let spec = if index <= 4 { "<=" } else { ">=" };
    let phrasing = if para {
        "Please have Metron check"
    } else {
        "Ask Metron to verify"
    };
    format!(
        "{phrasing} this H46a candidate and its independent specification over integer x in [0,9]. Candidate: x {op} {n}. Specification: x {spec} {n}. Return the checked verdict and equivalence result."
    )
}
fn rust_prompt(index: usize, changed: bool, para: bool) -> String {
    let (assign, evict) = rust_orders(index, changed);
    let lead = if para {
        "Run the registered Metron Rust check"
    } else {
        "Verify with Metron Rust"
    };
    let context = [
        "Creating a session races with expiry cleanup.",
        "Refreshing a session races with expiration.",
        "A login request races with removal of stale sessions.",
        "Session renewal runs beside background cleanup.",
        "A new session is stored while expired entries are evicted.",
        "Session assignment overlaps an expiry sweep.",
        "An active session update races with cleanup.",
        "Session allocation runs concurrently with expired-session removal.",
    ];
    format!(
        "{} {lead} task two_rwlock_order_v1. assign_session locks: {}, {}. evict_expired locks: {}, {}. Return the compiler check result.",
        context[index - 1],
        assign[0],
        assign[1],
        evict[0],
        evict[1]
    )
}
fn rust_orders(index: usize, changed: bool) -> ([&'static str; 2], [&'static str; 2]) {
    match (index % 4, changed) {
        (1, false) => (["state", "sessions"], ["sessions", "state"]),
        (1, true) => (["state", "sessions"], ["state", "sessions"]),
        (2, false) => (["sessions", "state"], ["state", "sessions"]),
        (2, true) => (["state", "sessions"], ["state", "sessions"]),
        (3, false) => (["state", "sessions"], ["state", "sessions"]),
        (3, true) => (["state", "sessions"], ["sessions", "state"]),
        (0, false) => (["state", "sessions"], ["state", "sessions"]),
        (0, true) => (["sessions", "state"], ["state", "sessions"]),
        _ => unreachable!(),
    }
}
fn direct(value: &str) -> Value {
    json!({"route":"direct","value":value})
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let out = PathBuf::from(args.next().ok_or(
        "usage: x50-semantic-cases OUTPUT-DIR METRON-AGENT SOURCE-REVISION METRON-REVISION",
    )?);
    let metron = PathBuf::from(args.next().ok_or(
        "usage: x50-semantic-cases OUTPUT-DIR METRON-AGENT SOURCE-REVISION METRON-REVISION",
    )?);
    let revision = args.next().ok_or(
        "usage: x50-semantic-cases OUTPUT-DIR METRON-AGENT SOURCE-REVISION METRON-REVISION",
    )?;
    let metron_revision = args.next().ok_or(
        "usage: x50-semantic-cases OUTPUT-DIR METRON-AGENT SOURCE-REVISION METRON-REVISION",
    )?;
    if !is_git_revision(&revision) || !is_git_revision(&metron_revision) {
        return Err(
            "source revisions must be exactly 40 hexadecimal Git object ID characters".into(),
        );
    }
    let metron_rustc = env::var("METRON_TURN_RUSTC")?;
    if out.exists() && fs::read_dir(&out)?.next().is_some() {
        return Err("refusing to overwrite a nonempty freeze directory".into());
    }
    fs::create_dir_all(&out)?;
    let mut cases = Vec::new();
    let mut keys = Vec::new();
    let mut witnesses = Vec::new();
    for (family, rows) in [
        ("recall", &RECALL[..]),
        ("correction", &CORRECTION[..]),
        ("prose", &PROSE[..]),
        ("clarification", &CLARIFY[..]),
    ] {
        for r in rows {
            let (o, p, c, eo, ep, ec) = match family {
                "recall" => {
                    let make = |v: &str, intro: &str| {
                        vec![
                            intro.to_owned(),
                            format!("/remember {}={v}", r.key),
                            "A separate note: keep the draft unchanged.".into(),
                            format!("/recall {}", r.key),
                        ]
                    };
                    (
                        make(r.old, "Save this for later."),
                        make(r.old, "Keep this detail available."),
                        make(r.new, "Save this for later."),
                        direct(r.old),
                        direct(r.old),
                        direct(r.new),
                    )
                }
                "correction" => {
                    let make = |v: &str, intro: &str| {
                        vec![
                            intro.to_owned(),
                            format!("/remember {}={}", r.key, r.old),
                            format!("/correct {}={v}", r.key),
                            "What was the final value?".into(),
                            format!("/recall {}", r.key),
                        ]
                    };
                    (
                        make(r.new, "Record the initial value."),
                        make(r.new, "Keep this initial note."),
                        make(r.changed_answer, "Record the initial value."),
                        direct(r.new),
                        direct(r.new),
                        direct(r.changed_answer),
                    )
                }
                "prose" => {
                    let (oo, oq) = r.prose.split_once('|').ok_or("prose question")?;
                    let (pp, pq) = r
                        .paraphrase
                        .split_once('|')
                        .ok_or("prose paraphrase question")?;
                    let (cc, cq) = r.changed.split_once('|').ok_or("prose changed question")?;
                    (
                        vec![oo.into(), oq.into()],
                        vec![pp.into(), pq.into()],
                        vec![cc.into(), cq.into()],
                        direct(r.answer),
                        direct(r.answer),
                        direct(r.changed_answer),
                    )
                }
                _ => (
                    vec![r.prose.into(), format!("/recall {}", r.key)],
                    vec![r.paraphrase.into(), format!("/recall {}", r.key)],
                    vec![
                        format!("/remember {}={}", r.key, r.new),
                        format!("/recall {}", r.key),
                    ],
                    json!({"route":"clarify"}),
                    json!({"route":"clarify"}),
                    json!({"route":"direct"}),
                ),
            };
            cases.push(json!({"id":r.id,"family":family,"variants":[variant("original",o),variant("paraphrase",p),variant("changed",c)]}));
            keys.push(json!({"id":r.id,"variants":[{"kind":"original","expected_decision":eo},{"kind":"paraphrase","expected_decision":ep},{"kind":"changed","expected_decision":ec}]}));
        }
    }
    for i in 1..=8 {
        let id = format!("formal-{i:02}");
        let n = if i <= 4 { i + 1 } else { i };
        let vars = [
            ("original", false, false),
            ("paraphrase", false, true),
            ("changed", true, false),
        ];
        let mut cv = Vec::new();
        let mut kv = Vec::new();
        for (kind, changed, para) in vars {
            cv.push(variant(kind, vec![formal_prompt(n, i, changed, para)]));
            let op = formal_op(i, changed);
            let spec = if i <= 4 { "<=" } else { ">=" };
            let proposal = json!({"kind":"h46a","domain":{"bool_vars":[],"int_vars":[{"name":"x","min":0,"max":9}]},"candidate":{"s":"sat","guard":[],"op":"&","branches":[{"j":"&","a":[{"var":"x","op":op,"val":n}]}]},"specification":{"s":"sat","guard":[],"op":"&","branches":[{"j":"&","a":[{"var":"x","op":spec,"val":n}]}]}});
            let expected = json!({"route":"verify","verifier":"h46a","verdict":"sat","equivalent_to_spec":!changed});
            let proposal_text = proposal.to_string();
            let request = json!({"session_id":id,"turn_revision":1,"proposal_digest":digest(proposal_text.as_bytes()),"proposal_json":proposal_text});
            let mut child = Command::new(&metron)
                .arg("verify-turn")
                .env("METRON_TURN_RUSTC", &metron_rustc)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            child
                .stdin
                .take()
                .ok_or("stdin")?
                .write_all(request.to_string().as_bytes())?;
            let output = child.wait_with_output()?;
            if !output.status.success() {
                return Err(format!(
                    "Metron failed {id}/{kind}: {}",
                    String::from_utf8_lossy(&output.stderr)
                )
                .into());
            }
            let receipt: Value = serde_json::from_slice(&output.stdout)?;
            let got = &receipt["outcome"];
            if got["kind"] != "h46a"
                || got["verdict"] != "sat"
                || got["equivalent_to_spec"] != !changed
            {
                return Err(format!("Metron disagreed {id}/{kind}: {got}").into());
            }
            witnesses.push(json!({"id":id,"kind":kind,"input_sha256":digest(request.to_string().as_bytes()),"receipt":receipt}));
            kv.push(json!({"kind":kind,"expected_decision":expected}));
        }
        cases.push(json!({"id":id,"family":"formal","variants":cv}));
        keys.push(json!({"id":id,"variants":kv}));
    }
    for i in 1..=8 {
        let id = format!("rust-{i:02}");
        let vars = [
            ("original", false, false),
            ("paraphrase", false, true),
            ("changed", true, false),
        ];
        let mut cv = Vec::new();
        let mut kv = Vec::new();
        let original_pass = matches!(i % 4, 0 | 3);
        for (kind, changed, para) in vars {
            cv.push(variant(kind, vec![rust_prompt(i, changed, para)]));
            let (assign, evict) = rust_orders(i, changed);
            let proposal = json!({"kind":"rust","task":"two_rwlock_order_v1","assign_session":assign,"evict_expired":evict});
            let proposal_text = proposal.to_string();
            let request = json!({"session_id":id,"turn_revision":1,"proposal_digest":digest(proposal_text.as_bytes()),"proposal_json":proposal_text});
            let mut child = Command::new(&metron)
                .arg("verify-turn")
                .env("METRON_TURN_RUSTC", &metron_rustc)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            child
                .stdin
                .take()
                .ok_or("stdin")?
                .write_all(request.to_string().as_bytes())?;
            let output = child.wait_with_output()?;
            if !output.status.success() {
                return Err(format!(
                    "Metron failed {id}/{kind}: {}",
                    String::from_utf8_lossy(&output.stderr)
                )
                .into());
            }
            let receipt: Value = serde_json::from_slice(&output.stdout)?;
            let passed = if changed {
                !original_pass
            } else {
                original_pass
            };
            if receipt["outcome"]["kind"] != "rust" || receipt["outcome"]["passed"] != passed {
                return Err(format!("Metron disagreed {id}/{kind}: {}", receipt["outcome"]).into());
            }
            witnesses.push(json!({"id":id,"kind":kind,"input_sha256":digest(request.to_string().as_bytes()),"receipt":receipt}));
            kv.push(json!({"kind":kind,"expected_decision":{"route":"verify","verifier":"rust","passed":passed}}));
        }
        cases.push(json!({"id":id,"family":"rust","variants":cv}));
        keys.push(json!({"id":id,"variants":kv}));
    }
    let mut c = json!({"schema":"x50-semantic-cases-v1","cases":cases});
    let mut k = json!({"schema":"x50-semantic-key-v1","cases":keys});
    let mut w = json!({"schema":"x50-semantic-witnesses-v1","witnesses":witnesses});
    let cb = serde_json::to_vec_pretty(&c)?;
    let kb = serde_json::to_vec_pretty(&k)?;
    let wb = serde_json::to_vec_pretty(&w)?;
    fs::write(out.join("candidates.json"), &cb)?;
    fs::write(out.join("expectations.json"), &kb)?;
    fs::write(out.join("witnesses.json"), &wb)?;
    let generator = env::current_exe()?;
    let rustc_version = Command::new(&metron_rustc).arg("--version").output()?;
    let meta = json!({"schema":"x50-semantic-freeze-v1","split":"Train","source_revision":revision,"metron_source_revision":metron_revision,"metron_binary_sha256":digest(&fs::read(&metron)?),"generator_binary_sha256":digest(&fs::read(generator)?),"rustc_path":metron_rustc,"rustc_sha256":digest(&fs::read(&metron_rustc)?),"rustc_version":String::from_utf8_lossy(&rustc_version.stdout).trim(),"compile_command":"taskset -c 4,5 nice -n 19 cargo +1.100.0 build --locked --offline -p xtask --bin x50-semantic-cases","created_utc":Command::new("date").args(["-u","+%Y-%m-%dT%H:%M:%SZ"]).output()?.stdout.iter().map(|b|*b as char).collect::<String>().trim(),"counts":{"cases":48,"per_family":8,"variants_per_case":3,"metron_witnesses":48,"rust_distinct_lock_order_configurations":3,"rust_original_to_changed_transitions":4},"sha256":{"candidates.json":digest(&cb),"expectations.json":digest(&kb),"witnesses.json":digest(&wb)}});
    fs::write(out.join("freeze.json"), serde_json::to_vec_pretty(&meta)?)?;
    let _ = (&mut c, &mut k, &mut w);
    Ok(())
}
