use super::{Result, checked, load};
use clap::Args;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Args)]
pub(super) struct Collect {
    #[arg(long)]
    manifest: PathBuf,
    #[arg(long)]
    root: PathBuf,
    #[arg(long)]
    split: String,
    #[arg(long)]
    metron: PathBuf,
    /// New arm directory called baseline, learned, reset or wrong.
    #[arg(long)]
    output: PathBuf,
    #[arg(long, requires = "barb_bin")]
    model: Option<PathBuf>,
    #[arg(long, requires = "model")]
    barb_bin: Option<PathBuf>,
    #[arg(long, requires = "onnx_runtime")]
    language_model: Option<PathBuf>,
    #[arg(long, requires = "language_model")]
    onnx_runtime: Option<PathBuf>,
    /// Frozen dev nomination with manifest, model_sha256 and binary_sha256.
    #[arg(long)]
    nomination: Option<PathBuf>,
}
fn hash_file(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn write_json(path: &Path, value: &Value) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}
/// Freeze donors using only source transcripts from the matched deterministic baseline.
/// Match the incoming event channel and observation date and prefer a different predecision view.
fn donor(baseline: &Path, case: &super::Case, all: &[super::Case]) -> Result<(Value, Value)> {
    fn key(row: &Value) -> Value {
        let e = &row["event"]["input"];
        match e["kind"].as_str() {
            Some("observation") => json!([e["kind"], e["source_revision"], e["estimate"]]),
            Some("user") => json!([e["kind"], e["proposal"]["kind"]]),
            _ => json!([e["kind"]]),
        }
    }
    let trace =
        |id: &str| super::score::read_trace(&fs::read(baseline.join(format!("{id}.jsonl")))?);
    let mut pool = Vec::new();
    for other in all
        .iter()
        .filter(|c| c.split == case.split && c.family != case.family)
    {
        let Ok(rows) = trace(&other.id) else { continue };
        for row in rows
            .into_iter()
            .filter(|r| r["receipt"]["decision"].is_object())
        {
            pool.push((
                key(&row),
                other.id.as_str(),
                row["event_id"].clone(),
                row["receipt"]["decision"]["features"].clone(),
            ));
        }
    }
    let mut states = BTreeMap::new();
    let mut sources = BTreeMap::new();
    for row in trace(&case.id)?
        .into_iter()
        .filter(|r| r["receipt"]["decision"].is_object())
    {
        let k = key(&row);
        let own = &row["receipt"]["decision"]["features"];
        let (_, other, event, features) = pool
            .iter()
            .filter(|(dk, _, _, _)| dk[0] == k[0])
            .min_by_key(|(dk, _, _, f)| (dk != &k, f == own))
            .ok_or("no disjoint donor for channel")?;
        let id = row["event_id"]
            .as_str()
            .ok_or("missing event id")?
            .to_string();
        let dk = &pool
            .iter()
            .find(|p| p.1 == *other && p.2 == *event)
            .ok_or("bad donor")?
            .0;
        sources.insert(id.clone(),json!({"episode":other,"event":event,"same_channel_date_and_revision":dk==&k,"changed":features!=own}));
        states.insert(id, features.clone());
    }
    Ok((json!(states), json!(sources)))
}
impl Collect {
    pub(super) fn run(self) -> Result<()> {
        let m = load(&self.manifest)?;
        let manifest = hash_file(&self.manifest)?;
        if !["dev", "confirm"].contains(&self.split.as_str()) {
            return Err("collect needs dev or confirm".into());
        }
        let arm = self
            .output
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("missing arm")?;
        let history = match arm {
            "learned" | "baseline" => "real",
            "reset" => "reset",
            "wrong" => "wrong",
            _ => return Err("unknown arm directory".into()),
        };
        if (arm == "baseline") != self.model.is_none() {
            return Err("arm/model mismatch".into());
        }
        let model = self.model.as_deref().map(hash_file).transpose()?;
        let binary = self.barb_bin.as_deref().map(hash_file).transpose()?;
        if self.split == "confirm" && arm != "baseline" {
            let value: Value = serde_json::from_slice(&fs::read(
                self.nomination
                    .as_ref()
                    .ok_or("confirm needs a frozen nomination")?,
            )?)?;
            if value["manifest"] != manifest
                || value["model_sha256"].as_str() != model.as_deref()
                || value["binary_sha256"].as_str() != binary.as_deref()
            {
                return Err("confirm nomination mismatch".into());
            }
        }
        let source = hash_file(&self.metron)?;
        fs::create_dir(&self.output)?;
        let run = json!({"arm":arm,"split":self.split,"manifest":manifest,"metron_sha256":source,"model_sha256":model,"binary_sha256":binary,"language_model":self.language_model,"onnx_runtime_sha256":self.onnx_runtime.as_deref().map(hash_file).transpose()?});
        write_json(&self.output.join("run.json"), &run)?;
        let mut failures = 0;
        for c in m.cases.iter().filter(|c| c.split == self.split) {
            // Candidates have no access to keys through this command's arguments or input.
            let scenario = self
                .root
                .join(&self.split)
                .join("scenarios")
                .join(format!("{}.json", c.id));
            checked(&scenario, &c.scenario_sha256)?;
            let collect = || -> Result<()> {
                let mk = |ext: &str| self.output.join(format!("{}.{ext}", c.id));
                let donor_path = mk("donor");
                if arm == "wrong" {
                    let baseline = self.output.with_file_name("baseline");
                    let (states, sources) = donor(&baseline, c, &m.cases)?;
                    write_json(&donor_path, &states)?;
                    write_json(&mk("donor-sources"), &sources)?;
                }
                let invoke = |mode: &str, journal: &Path, destination: &Path| -> Result<()> {
                    let mut cmd = Command::new(&self.metron);
                    cmd.args(["holarchy", mode, "--journal"]).arg(journal);
                    if mode == "run" {
                        cmd.arg("--scenario").arg(&scenario);
                        if let (Some(p), Some(hash), Some(b), Some(bh)) =
                            (&self.model, &model, &self.barb_bin, &binary)
                        {
                            cmd.arg("--barb-bin")
                                .arg(b)
                                .arg("--barb-bin-sha256")
                                .arg(bh)
                                .arg("--model")
                                .arg(p)
                                .arg("--model-sha256")
                                .arg(hash)
                                .arg("--history")
                                .arg(history);
                            if arm == "wrong" {
                                cmd.arg("--donor").arg(&donor_path);
                            }
                        }
                        if let (Some(m), Some(o)) = (&self.language_model, &self.onnx_runtime) {
                            cmd.arg("--language-model")
                                .arg(m)
                                .arg("--onnx-runtime")
                                .arg(o);
                        }
                    }
                    let stderr = fs::OpenOptions::new()
                        .append(true)
                        .create(true)
                        .open(mk("stderr"))?;
                    let status = cmd
                        .stdin(Stdio::null())
                        .stdout(fs::File::create(destination)?)
                        .stderr(stderr)
                        .status()?;
                    if !status.success() {
                        return Err(format!("{mode} exited {status}").into());
                    }
                    Ok(())
                };
                let journal = mk("redb");
                invoke("run", &journal, &mk("jsonl"))?;
                invoke("replay", &journal, &mk("replay"))?;
                if arm == "baseline" {
                    invoke("run", &mk("fresh.redb"), &mk("fresh"))?;
                }
                Ok(())
            };
            if let Err(error) = collect() {
                fs::write(
                    self.output.join(format!("{}.failed", c.id)),
                    error.to_string(),
                )?;
                failures += 1;
            }
        }
        eprintln!(
            "collected {arm} on {}; failed episodes: {failures}",
            self.split
        );
        Ok(())
    }
}
