//! Types, policies, and audit structs for parametric `S1..S5` `train_lease_v1.json` partitioning.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::harvest_audit::BarbOverlapAudit;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum LeaseStratum {
    S1,
    S2,
    S3,
    S4,
    S5,
}

impl LeaseStratum {
    pub const ALL: [Self; 5] = [Self::S1, Self::S2, Self::S3, Self::S4, Self::S5];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::S1 => "S1",
            Self::S2 => "S2",
            Self::S3 => "S3",
            Self::S4 => "S4",
            Self::S5 => "S5",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LeasePartitionPolicy {
    pub phase1_weights: BTreeMap<String, f64>,
    pub phase2_weights: BTreeMap<String, f64>,
    pub stratum_priority: Vec<LeaseStratum>,
    pub extra_group_meta_keys: Vec<String>,
    pub modality_stratum_map: BTreeMap<String, LeaseStratum>,
    pub allow_empty_strata: bool,
    pub require_zero_eval_overlap: bool,
}

impl Default for LeasePartitionPolicy {
    fn default() -> Self {
        let phase1_weights = BTreeMap::from([
            ("S1".into(), 0.25),
            ("S2".into(), 0.35),
            ("S3".into(), 0.20),
            ("S4".into(), 0.15),
            ("S5".into(), 0.05),
        ]);
        let phase2_weights = BTreeMap::from([
            ("S1".into(), 0.15),
            ("S2".into(), 0.20),
            ("S3".into(), 0.30),
            ("S4".into(), 0.25),
            ("S5".into(), 0.10),
        ]);
        let modality_stratum_map = BTreeMap::from([
            ("transition_world".into(), LeaseStratum::S1),
            ("formal_spec_cir".into(), LeaseStratum::S1),
            ("verifier_contrastive_1bit".into(), LeaseStratum::S2),
            ("verifier_contrastive_z3".into(), LeaseStratum::S2),
            ("formal_spec_compact_sir".into(), LeaseStratum::S3),
            ("evidence_claim".into(), LeaseStratum::S3),
            ("ltl_temporal".into(), LeaseStratum::S3),
            ("graph_reachability".into(), LeaseStratum::S3),
            ("synthesis_ast".into(), LeaseStratum::S3),
            ("sansio_rust".into(), LeaseStratum::S5),
            ("exercism_rust".into(), LeaseStratum::S5),
        ]);
        Self {
            phase1_weights,
            phase2_weights,
            stratum_priority: vec![
                LeaseStratum::S5,
                LeaseStratum::S4,
                LeaseStratum::S3,
                LeaseStratum::S2,
                LeaseStratum::S1,
            ],
            extra_group_meta_keys: vec![
                "template_family".into(),
                "parent_root".into(),
                "ast_hash".into(),
                "truth_signature".into(),
                "family_id".into(),
            ],
            modality_stratum_map,
            allow_empty_strata: false,
            require_zero_eval_overlap: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StratumPartitionSummary {
    pub stratum: LeaseStratum,
    pub component_count: usize,
    pub record_count: usize,
    pub phase1_weight: f64,
    pub phase2_weight: f64,
    pub studies: BTreeMap<String, usize>,
    pub modalities: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LeaseComponent {
    pub component_id: String,
    pub stratum: LeaseStratum,
    pub record_ids: Vec<String>,
    pub prompt_sha256s: Vec<String>,
    pub origin_studies: Vec<String>,
    pub modalities: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StratumDisjointnessAudit {
    pub cross_stratum_component_collisions: usize,
    pub cross_stratum_record_collisions: usize,
    pub cross_stratum_prompt_collisions: usize,
    pub cross_stratum_cluster_collisions: usize,
    pub cross_stratum_task_collisions: usize,
    pub cross_stratum_prose_collisions: usize,
    pub all_zero: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrainLeaseV1 {
    pub schema: String,
    pub source_jsonl_sha256: Option<String>,
    pub policy: LeasePartitionPolicy,
    pub total_records: usize,
    pub total_components: usize,
    pub strata: BTreeMap<String, StratumPartitionSummary>,
    pub disjointness_audit: StratumDisjointnessAudit,
    pub overlap_audit: BarbOverlapAudit,
    pub components: Vec<LeaseComponent>,
}
