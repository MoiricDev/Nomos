//! Types, parity helper, and JSON artifact sink for Study X-46 `export-x46-eval`.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::benchmark::Split;
use crate::surface_ir::{
    H46aProposal, LowerOutcome, compact_sir_json_schema_for_descriptor,
    h46a_json_schema_for_descriptor, lower_to_core_cir, parse_h46a_proposal,
};
use crate::x44_study::export::{X44StudyPromptCase, X44StudyPromptsDoc};
use crate::x44_study::worlds::X44World;
use crate::x44_study::{StudyDomain, direct_dnf_json_schema_for_descriptor};
use crate::x45_study::eval_export::X45StudySanityReceipt;
use crate::x45_study::frames_x45::{
    X45Representation, h46a_system_prompt_for_domain, json_schema_for_x45_domain,
    sansio_system_prompt, system_prompt_for_x45_domain,
};
use crate::x45_study::sansio_swe::SansIoTask;

use super::sansio_bench48::Bench48OverlapReport;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X46EvalRepr {
    DirectDnf,
    CompactSir,
    H46a,
}

impl X46EvalRepr {
    pub const ALL: [Self; 3] = [Self::DirectDnf, Self::CompactSir, Self::H46a];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectDnf => "direct_dnf",
            Self::CompactSir => "compact_sir",
            Self::H46a => "h46a",
        }
    }

    pub fn target_name(self) -> &'static str {
        match self {
            Self::DirectDnf => "CirProposal",
            Self::CompactSir => "CompactSirProposal",
            Self::H46a => "H46aProposal",
        }
    }

    pub fn system_prompt(self, domain: StudyDomain) -> String {
        match self {
            Self::DirectDnf => system_prompt_for_x45_domain(domain, X45Representation::DirectDnf),
            Self::CompactSir => system_prompt_for_x45_domain(domain, X45Representation::CompactSir),
            Self::H46a => h46a_system_prompt_for_domain(domain),
        }
    }

    pub fn json_schema(self, domain: StudyDomain) -> Value {
        let desc = domain.descriptor();
        match self {
            Self::DirectDnf => direct_dnf_json_schema_for_descriptor(&desc),
            Self::CompactSir => compact_sir_json_schema_for_descriptor(&desc),
            Self::H46a => h46a_json_schema_for_descriptor(&desc),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X46EvalExportConfig {
    pub verify_bench48_gold: bool,
    pub bench48_timeout_ms: u64,
}

impl Default for X46EvalExportConfig {
    fn default() -> Self {
        Self {
            verify_bench48_gold: true,
            bench48_timeout_ms: 4_000,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X46EvalSanityReceipt {
    pub schema: String,
    pub x45_sanity: X45StudySanityReceipt,
    pub h46a_worlds_checked: usize,
    pub h46a_worlds_passed: usize,
    pub bench48_overlap: Bench48OverlapReport,
    pub bench48_gold_passed: Option<usize>,
    pub bench48_gold_total: usize,
    pub passed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X46EvalManifest {
    pub schema: String,
    pub sanity_receipt_sha256: String,
    pub retrieval_metrics_sha256: String,
    pub frame_digests: BTreeMap<String, String>,
    pub prompts_paths: BTreeMap<String, String>,
    pub prompts_sha256: BTreeMap<String, String>,
    pub prompts_counts: BTreeMap<String, usize>,
    pub prompts_representations: BTreeMap<String, String>,
}

#[derive(Default)]
pub(crate) struct ExportSink {
    pub paths: BTreeMap<String, String>,
    pub shas: BTreeMap<String, String>,
    pub counts: BTreeMap<String, usize>,
    pub reprs: BTreeMap<String, String>,
}

impl ExportSink {
    pub fn save(&mut self, out_dir: &Path, key: &str, doc: &X44StudyPromptsDoc) -> Result<()> {
        let p = out_dir.join(format!("prompts_{key}.json"));
        self.shas.insert(key.into(), write_json_sha(&p, doc)?);
        self.paths.insert(key.into(), p.display().to_string());
        self.counts.insert(key.into(), doc.cases.len());
        self.reprs.insert(key.into(), doc.representation.clone());
        Ok(())
    }
}

pub(crate) fn write_json_sha<T: Serialize>(path: &Path, val: &T) -> Result<String> {
    let raw = (serde_json::to_string_pretty(val)? + "\n").into_bytes();
    let mut h = Sha256::new();
    h.update(&raw);
    fs::write(path, &raw).with_context(|| format!("write {}", path.display()))?;
    Ok(format!("{:x}", h.finalize()))
}

pub(crate) fn domain_maps(
    repr: X46EvalRepr,
) -> (BTreeMap<String, String>, BTreeMap<String, Value>) {
    let (mut sys, mut sch) = (BTreeMap::new(), BTreeMap::new());
    for d in StudyDomain::ALL {
        sys.insert(d.frame_id().into(), repr.system_prompt(d));
        sch.insert(d.frame_id().into(), repr.json_schema(d));
    }
    (sys, sch)
}

pub(crate) fn verify_h46a_world_parity(worlds: &[&X44World]) -> Result<(usize, usize)> {
    let (mut checked, mut passed) = (0usize, 0usize);
    for w in worlds.iter().filter(|w| w.kind.expects_ground()) {
        checked += 1;
        let desc = w.domain.descriptor();
        let h46a = H46aProposal::from_surface_wire(&w.gold_wire);
        let parsed =
            parse_h46a_proposal(&serde_json::to_string(&h46a)?).map_err(|e| anyhow::anyhow!(e))?;
        let sir = parsed
            .to_surface_ir(&desc)
            .map_err(|e| anyhow::anyhow!(e))?;
        let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, &desc) else {
            bail!("H46a parity lowering failed on {}", w.cluster_id);
        };
        if lowered.descriptor_proposal != w.gold_direct_dnf {
            bail!("H46a parity mismatch vs direct_dnf on {}", w.cluster_id);
        }
        passed += 1;
    }
    Ok((checked, passed))
}

pub(crate) fn build_sansio_doc(
    split: Split,
    subset: &str,
    tasks: &[&SansIoTask],
) -> X44StudyPromptsDoc {
    let dummy_schema =
        json_schema_for_x45_domain(StudyDomain::AccessControl, X45Representation::DirectDnf);
    let system_prompts = BTreeMap::from([("rust_sansio_v1".into(), sansio_system_prompt().into())]);
    let schemas = BTreeMap::from([("rust_sansio_v1".into(), dummy_schema.clone())]);
    let cases = tasks
        .iter()
        .map(|t| X44StudyPromptCase {
            cluster_id: t.task_id.into(),
            domain: "rust_sansio_v1".into(),
            user_prompt: t.user_prompt.into(),
        })
        .collect();
    X44StudyPromptsDoc {
        schema: "violet-x46-study-prompts-v1".into(),
        split,
        subset: subset.into(),
        representation: "shared".into(),
        retriever: "none".into(),
        cir_json_schema: dummy_schema,
        system_prompts,
        schemas,
        cases,
    }
}
