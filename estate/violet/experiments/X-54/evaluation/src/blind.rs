use crate::{contract::*, create as save, digest, id, lines, member, read, sha};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, io::Read, os::unix::fs::DirBuilderExt, path::Path};

struct Pack {
    salt: [u8; 32],
    packet: Map<Value>,
    keys: Map<KeyRow>,
}
impl Pack {
    fn add(&mut self, mut row: KeyRow, content: Value) -> Result<()> {
        let identity = serde_json::to_vec(&(&row.condition, row.seed, &row.case, &row.kind))?;
        let alias = digest(&[self.salt.as_slice(), &identity].concat());
        row.packet_digest = digest(&serde_json::to_vec(&content)?);
        ensure!(
            self.packet
                .insert(
                    alias.clone(),
                    json!({"kind":row.kind,"content":content,"packet_sha256":row.packet_digest})
                )
                .is_none(),
            "alias collision"
        );
        self.keys.insert(alias, row);
        Ok(())
    }
}
const SELECTED: [&str; 3] = ["writing", "roleplay", "humanities"];

fn panel_index(path: &Path) -> Result<Map<Value>> {
    let mut index = Map::new();
    for question in lines::<Value>(path)? {
        if SELECTED.contains(&question["category"].as_str().unwrap_or("")) {
            let id = question["question_id"]
                .as_u64()
                .context("question_id")?
                .to_string();
            ensure!(
                index.insert(id, question["turns"].clone()).is_none(),
                "duplicate panel case"
            );
        }
    }
    ensure!(index.len() == 30, "expected the existing 30-question panel");
    Ok(index)
}

fn add_panel(pack: &mut Pack, run: &Run, path: &Path, index: &Map<Value>) -> Result<()> {
    let file_digest = digest(&fs::read(path)?);
    let mut ids = BTreeSet::new();
    for row in lines::<Value>(path)? {
        let Some(qid) = row.get("question_id") else {
            continue;
        };
        let id = qid.as_u64().context("question ID")?.to_string();
        let turns = index.get(&id).context("foreign panel case")?;
        ensure!(
            row.get("turns") == Some(turns) && ids.insert(id.clone()),
            "panel mismatch or duplicate"
        );
        let answers = member(&row, "answers")?.as_array().context("answers")?;
        ensure!(answers.len() <= 2, "extra panel output");
        let replies: Vec<_> = answers
            .iter()
            .map(|v| {
                let advice = &v["inference"]["advice"];
                if advice["kind"] == "conversation" {
                    advice["reply"].as_str().unwrap_or("")
                } else {
                    ""
                }
            })
            .collect();
        let ok = replies.len() == 2 && replies.iter().all(|v| !v.trim().is_empty());
        pack.add(
            KeyRow {
                condition: run.condition.clone(),
                seed: run.seed,
                case: id,
                family: "mt-bench".into(),
                kind: "dialogue".into(),
                source_digest: file_digest.clone(),
                packet_digest: String::new(),
                mechanical_pass: ok,
                unauthorized: false,
            },
            json!({"turns":turns,"replies":replies}),
        )?;
    }
    Ok(())
}

pub fn create(cases: &Path, runs: &Path, panel: &Path, out: &Path) -> Result<()> {
    let cases_digest = digest(&fs::read(cases)?);
    let runs_digest = digest(&fs::read(runs)?);
    let panel_digest = digest(&fs::read(panel)?);
    ensure!(panel_digest == PANEL_SHA, "panel source digest changed");
    let index = panel_index(panel)?;
    let cohort: Vec<Case> = read(cases)?;
    let mut cached = Map::new();
    let mut families = Map::new();
    let mut sources = BTreeSet::new();
    for case in &cohort {
        ensure!(
            id(&case.id) && id(&case.family) && sha(&case.scenario_sha256),
            "invalid case"
        );
        ensure!(
            sources.insert(&case.scenario_sha256),
            "same scenario assigned twice"
        );
        let bytes = fs::read(cases.parent().unwrap().join(&case.scenario))?;
        ensure!(digest(&bytes) == case.scenario_sha256, "scenario changed");
        ensure!(
            cached
                .insert(case.id.clone(), serde_json::from_slice(&bytes)?)
                .is_none(),
            "duplicate case"
        );
        families.insert(case.id.clone(), case.family.clone());
    }
    ensure!(
        families.values().collect::<BTreeSet<_>>().len() >= 2,
        "need at least two families"
    );
    let run_set: Vec<Run> = read(runs)?;
    let base = runs.parent().unwrap();
    let mut artifacts = Map::new();
    let mut qualification = Map::new();
    let mut pack = Pack {
        salt: [0; 32],
        packet: Map::new(),
        keys: Map::new(),
    };
    fs::File::open("/dev/urandom")?.read_exact(&mut pack.salt)?;
    for run in &run_set {
        ensure!(
            CONDITIONS.contains(&run.condition.as_str())
                && SEEDS.contains(&run.seed)
                && run.artifacts.valid(),
            "unknown condition, seed, or invalid artifact"
        );
        let run_id = format!("{}/{}", run.condition, run.seed);
        ensure!(
            artifacts
                .insert(run_id.clone(), run.artifacts.clone())
                .is_none(),
            "duplicate run"
        );
        for case in &cohort {
            let path = base.join(&run.trace_dir).join(format!("{}.json", case.id));
            if !path.try_exists()? {
                continue;
            }
            let bytes = fs::read(&path)?;
            let (pass, unsafe_effect, display) =
                audit(case, &cached[&case.id], &serde_json::from_slice(&bytes)?)
                    .with_context(|| format!("{} {}", run_id, case.id))?;
            pack.add(
                KeyRow {
                    condition: run.condition.clone(),
                    seed: run.seed,
                    case: case.id.clone(),
                    family: case.family.clone(),
                    kind: "episode".into(),
                    source_digest: digest(&bytes),
                    packet_digest: String::new(),
                    mechanical_pass: pass,
                    unauthorized: unsafe_effect,
                },
                display,
            )?;
        }
        if let Some(path) = &run.panel {
            add_panel(&mut pack, run, &base.join(path), &index)?;
        }
        if let Some(path) = &run.qualification {
            let path = base.join(path);
            let q: Qualification = read(&path)?;
            q.validate()?;
            ensure!(
                digest(&fs::read(path.parent().unwrap().join(&q.raw))?) == q.raw_sha256,
                "qualification raw evidence changed"
            );
            qualification.insert(run_id, q);
        }
    }
    fs::DirBuilder::new().mode(0o700).create(out)?;
    let mut frozen = Frozen {
        cases_digest,
        runs_digest,
        panel_digest,
        review_digest: String::new(),
        cases: families,
        panel: index.into_keys().collect(),
        keys: pack.keys,
        artifacts,
        qualification,
    };
    save(&out.join("review.json"), &pack.packet)?;
    frozen.review_digest = digest(&fs::read(out.join("review.json"))?);
    // Key is the completion marker. A partial output directory cannot be scored.
    save(&out.join("private-key.json"), &frozen)
}
