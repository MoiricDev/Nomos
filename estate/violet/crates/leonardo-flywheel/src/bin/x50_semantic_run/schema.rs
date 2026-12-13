use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use leonardo_flywheel::sys_metrics::sha256_bytes;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use super::config::{Cohort, Config, FixturePin};

pub const DEPTHS: [u64; 4] = [1, 2, 8, 32];
pub const FROZEN_SCHEMA: &str = "x50-semantic-frozen-v1";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Original,
    Paraphrase,
    Changed,
}

pub const KINDS: [Kind; 3] = [Kind::Original, Kind::Paraphrase, Kind::Changed];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidates {
    pub schema: String,
    pub cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    pub family: String,
    pub variants: Vec<Variant>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    pub kind: Kind,
    pub turns: Vec<String>,
}

impl Candidates {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == "x50-semantic-cases-v1" && !self.cases.is_empty(),
            "invalid semantic candidates schema or empty cohort"
        );
        let mut ids = BTreeSet::new();
        for case in &self.cases {
            ensure!(
                !case.id.trim().is_empty()
                    && !case.family.trim().is_empty()
                    && ids.insert(&case.id),
                "invalid or duplicate case ID {:?}",
                case.id
            );
            ensure!(
                case.variants.len() == KINDS.len()
                    && case
                        .variants
                        .iter()
                        .map(|v| v.kind)
                        .collect::<BTreeSet<_>>()
                        == BTreeSet::from(KINDS),
                "case {} must have one variant of each kind",
                case.id
            );
            for variant in &case.variants {
                ensure!(
                    !variant.turns.is_empty()
                        && variant.turns.len() <= 256
                        && variant
                            .turns
                            .iter()
                            .all(|s| !s.trim().is_empty() && s.len() <= 24 * 1024),
                    "case {} has turns outside the BARB session bounds",
                    case.id
                );
            }
            let distinct: BTreeSet<_> =
                case.variants.iter().map(|variant| &variant.turns).collect();
            ensure!(
                distinct.len() == KINDS.len(),
                "case {} repeats dialogue",
                case.id
            );
        }
        Ok(())
    }

    pub fn validate_fixture(&self, fixture: &FixturePin, candidates_sha256: &str) -> Result<()> {
        fixture.validate()?;
        ensure!(
            fixture.candidates_sha256 == candidates_sha256,
            "candidate bytes differ from the pre-frozen fixture"
        );
        match fixture.cohort {
            Cohort::Train48 => {
                let mut families = BTreeMap::<&str, usize>::new();
                for case in &self.cases {
                    *families.entry(&case.family).or_default() += 1;
                }
                ensure!(
                    families
                        == BTreeMap::from([
                            ("clarification", 8),
                            ("correction", 8),
                            ("formal", 8),
                            ("prose", 8),
                            ("recall", 8),
                            ("rust", 8),
                        ]),
                    "Train cohort requires 48 cases with eight cases per registered family"
                );
            }
            Cohort::ProtocolSmoke => ensure!(
                self.cases.len() < 48,
                "smoke cohort must be smaller than Train48"
            ),
        }
        Ok(())
    }

    pub fn work(&self) -> impl Iterator<Item = (WorkKey, &Case, &Variant)> {
        let mut families = BTreeMap::<_, Vec<_>>::new();
        for case in &self.cases {
            families.entry(&case.family).or_default().push(case);
        }
        let max_cases = families.values().map(Vec::len).max().unwrap_or(0);
        (0..max_cases)
            .flat_map(move |index| {
                families
                    .values()
                    .filter_map(move |cases| cases.get(index).copied())
                    .collect::<Vec<_>>()
            })
            .flat_map(|case| {
                DEPTHS.into_iter().flat_map(move |depth| {
                    KINDS.into_iter().map(move |kind| {
                        let variant = case.variants.iter().find(|v| v.kind == kind).unwrap();
                        (
                            WorkKey {
                                depth,
                                id: case.id.clone(),
                                kind,
                            },
                            case,
                            variant,
                        )
                    })
                })
            })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkKey {
    pub depth: u64,
    pub id: String,
    pub kind: Kind,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunIdentity {
    pub runner_sha256: String,
    pub candidates_sha256: String,
    pub config_sha256: String,
    pub depths: [u64; 4],
    pub config: Config,
    pub cpu_affinity: String,
    pub environment: BTreeMap<String, Option<String>>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Frozen {
    pub schema: String,
    pub run: RunIdentity,
    pub episodes: Vec<Episode>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Episode {
    pub key: WorkKey,
    pub run_sha256: String,
    pub turns: Vec<Turn>,
    pub failure: Option<Failure>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub elapsed_ms: u64,
    pub response: Value,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureStage {
    ResetTransport,
    ResetResponse,
    TurnTransport,
    TurnResponse,
    TurnContract,
    RenderingFailure,
    FidelityFailure,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    pub stage: FailureStage,
    pub revision: u64,
    pub detail: String,
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<(T, String)> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let value =
        serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))?;
    Ok((value, sha256_bytes(&bytes)))
}

pub fn publish_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let pending = path.with_extension("pending");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&pending)
        .with_context(|| format!("creating {}", pending.display()))?;
    serde_json::to_writer(&mut file, value)?;
    writeln!(file)?;
    let mut permissions = file.metadata()?.permissions();
    permissions.set_readonly(true);
    file.set_permissions(permissions)?;
    file.sync_all()?;
    fs::hard_link(&pending, path)
        .with_context(|| format!("publishing {} without overwrite", path.display()))?;
    fs::remove_file(&pending)?;
    File::open(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?
    .sync_all()?;
    Ok(())
}
