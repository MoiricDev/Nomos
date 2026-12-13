//! Execute ready effects in one worker. All model and verifier commands come from the operator.
use super::{file_rows, rows, write_rows};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    path::Path,
    process::{Command, Stdio},
    time::Instant,
};
use violet_modules::{
    Catalog, Outcome, Reply,
    coordination::{CaseVerdicts, Coordinator, Effect, Observation, Role, VerificationPolicy},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    name: String,
    command: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    proposer: Endpoint,
    reviewer: Endpoint,
    evidence: Option<Endpoint>,
    #[serde(default)]
    evidence_policy: VerificationPolicy,
}

fn write_batch(path: &Path, values: &[impl Serialize]) -> Outcome<()> {
    let file = File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut writer = BufWriter::new(file);
    write_rows(&mut writer, values)?;
    writer.flush().map_err(|e| e.to_string())
}

fn read_batch<T: serde::de::DeserializeOwned>(path: &Path) -> Outcome<Vec<T>> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    rows(BufReader::new(file))
}

fn launch(endpoint: &Endpoint, input: &Path, output: &Path, log: &Path) -> Outcome<()> {
    let (program, args) = endpoint
        .command
        .split_first()
        .ok_or("missing endpoint command")?;
    let stdout = File::create_new(log).map_err(|e| e.to_string())?;
    let status = Command::new(program)
        .args(args)
        .arg(&endpoint.name)
        .arg(input)
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .status()
        .map_err(|e| format!("{}: {e}", endpoint.name))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{} returned {status}", endpoint.name))
    }
}

pub(super) fn execute(catalog: &Catalog, plan: &str, input: &str, attempt: &str) -> Outcome<Value> {
    let plan_bytes = fs::read(plan).map_err(|e| format!("{plan}: {e}"))?;
    let plan: Plan =
        serde_json::from_slice(&plan_bytes).map_err(|e| format!("invalid plan: {e}"))?;
    for endpoint in [&plan.proposer, &plan.reviewer]
        .into_iter()
        .chain(plan.evidence.as_ref())
    {
        if endpoint.name.trim().is_empty() || endpoint.command.first().is_none_or(|s| s.is_empty())
        {
            return Err("each endpoint requires a name and an executable".into());
        }
    }
    if plan
        .evidence
        .as_ref()
        .is_some_and(|e| e.name == plan.proposer.name || e.name == plan.reviewer.name)
    {
        return Err("the evidence evaluator must be distinct from the inference modules".into());
    }
    let mut core = Coordinator::with_policy(
        catalog,
        &plan.proposer.name,
        &plan.reviewer.name,
        file_rows(input)?,
        plan.evidence_policy,
    )?;
    let root = Path::new(attempt);
    fs::create_dir(root).map_err(|e| format!("new attempt: {e}"))?;
    fs::write(root.join("plan.json"), plan_bytes).map_err(|e| e.to_string())?;
    let mut journal = File::create_new(root.join("events.jsonl")).map_err(|e| e.to_string())?;
    let mut outstanding = 0;
    'drive: loop {
        let ready = core.pending();
        if ready.is_empty() {
            break;
        }
        for effect in ready {
            match effect {
                Effect::Infer {
                    role,
                    module,
                    cases,
                } => {
                    let (label, endpoint) = match role {
                        Role::Proposer => ("proposer", &plan.proposer),
                        Role::Reviewer => ("reviewer", &plan.reviewer),
                    };
                    if module != endpoint.name {
                        return Err("unexpected inference binding".into());
                    }
                    let dir = root.join(label);
                    fs::create_dir(&dir).map_err(|e| e.to_string())?;
                    let input = dir.join("requests.jsonl");
                    let output = dir.join("native");
                    write_batch(&input, &cases)?;
                    write_rows(
                        &mut journal,
                        &[
                            json!({"event":"inference_requested","role":role,"module":module,"cases":cases.len()}),
                        ],
                    )?;
                    let start = Instant::now();
                    launch(endpoint, &input, &output, &dir.join("launcher.stdout"))?;
                    let replies = read_batch::<Reply>(&output.join("predictions.jsonl"))?;
                    core.observe(Observation::Inference {
                        role,
                        module: module.clone(),
                        replies,
                    })?;
                    write_rows(
                        &mut journal,
                        &[
                            json!({"event":"inference_observed","role":role,"module":module,"elapsed_seconds":start.elapsed().as_secs_f64()}),
                        ],
                    )?;
                }
                Effect::Test { requests } => {
                    let input = root.join("evidence-requests.jsonl");
                    write_batch(&input, &requests)?;
                    write_rows(
                        &mut journal,
                        &[json!({"event":"evidence_requested","cases":requests.len()})],
                    )?;
                    let Some(endpoint) = &plan.evidence else {
                        outstanding = requests.len();
                        break 'drive;
                    };
                    let output = root.join("evidence");
                    launch(endpoint, &input, &output, &root.join("evaluator.stdout"))?;
                    let cases = read_batch::<CaseVerdicts>(&output.join("verdicts.jsonl"))?;
                    core.observe(Observation::Evidence {
                        evaluator: endpoint.name.clone(),
                        cases,
                    })?;
                    write_rows(
                        &mut journal,
                        &[json!({"event":"evidence_observed","evaluator":endpoint.name})],
                    )?;
                }
            }
        }
    }
    let resolutions = core
        .results()
        .ok_or("coordinator did not produce case decisions")?;
    // Publish only after every observed effect validated. Earlier native outputs remain diagnostic.
    let mut pending = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    write_rows(&mut pending, resolutions)?;
    pending.as_file().sync_all().map_err(|e| e.to_string())?;
    pending
        .persist_noclobber(root.join("decisions.jsonl"))
        .map_err(|e| e.to_string())?;
    Ok(json!({"cases":resolutions.len(),"pending_evidence_requests":outstanding}))
}
