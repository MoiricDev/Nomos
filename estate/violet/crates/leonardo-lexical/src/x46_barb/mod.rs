//! Study X-46/X-47 pre-flight & B.A.R.B. V0.2 modules (`SansIO-Bench-48`, experience harvester,
//! `S1..S5` connected-component lease partitioner, and unified-envelope X-46 eval exporter).
#![forbid(unsafe_code)]

pub mod b0_lexical_domains;
mod bench48_01;
mod bench48_02;
mod bench48_03;
mod bench48_04;
mod bench48_05;
mod bench48_06;
mod bench48_07;
mod bench48_08;
mod bench48_09;
mod bench48_10;
mod bench48_11;
mod bench48_12;
pub mod custodian1024;
mod custodian1024_sessions;
mod custodian1024_sim;
pub mod custodian_audit;
mod custodian_audit_sources;
pub mod custodian_sanity;
pub mod custodian_seal;
pub mod eval_export_types;
pub mod eval_export_x46;
pub mod experience_harvest;
pub mod harvest_audit;
pub mod harvest_disk;
pub mod harvest_exercism;
pub mod harvest_sources;
pub mod lease_partition;
pub mod lease_types;
pub mod sansio_bench48;
pub mod x17_fresh384;
mod x17_fresh384_gen;

pub use eval_export_x46::{
    X46EvalExportConfig, X46EvalManifest, X46EvalRepr, X46EvalSanityReceipt, export_x46_eval,
};
pub use experience_harvest::{BarbArtifactFile, BarbExperienceManifest, harvest_barb_experiences};
pub use harvest_audit::{BarbOverlapAudit, ExperienceRecordV0, audit_experiences_zero_overlap};
pub use lease_partition::{
    LeaseComponent, LeasePartitionPolicy, LeaseStratum, StratumDisjointnessAudit,
    StratumPartitionSummary, TrainLeaseV1, classify_record_stratum, partition_barb_train_lease,
    partition_barb_train_lease_jsonl,
};
pub use sansio_bench48::{
    Bench48GoldReport, Bench48OverlapReport, audit_bench48_zero_overlap, sansio_bench48_tasks,
    verify_bench48_gold_offline,
};
