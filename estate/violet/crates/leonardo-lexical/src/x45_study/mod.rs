//! Study X-45 full evaluation & training suite: Compact `SurfaceIR` v2, `0 CU` pure-Rust
//! `packet_norm.rs`, executable 24-task Pure-Rust Sans-I/O SWE benchmark + `rustc` grader,
//! `N = 1,792` + `fit128` matched training exporter, 544-world + 24-task eval exporter,
//! and dynamic uncensored + deadline scorer.
#![forbid(unsafe_code)]

pub mod eval_export;
pub mod frames_x45;
pub mod overlap_audit;
pub mod packet_norm;
mod packet_norm_policy;
mod sansio_ho_a;
mod sansio_ho_b;
mod sansio_ho_c;
pub mod sansio_swe;
mod sansio_tr_a;
mod sansio_tr_b;
mod sansio_tr_c;
pub mod score;
pub mod score_helpers;
pub mod train_export;
pub mod worlds_x45;

pub use eval_export::{
    X45EvalManifest, X45StudyPromptCase, X45StudyPromptsDoc, X45StudySanityReceipt,
    export_x45_eval, run_x45_study_sanity,
};
pub use frames_x45::{
    X45Representation, format_frame_header, format_unified_rule_envelope,
    format_x45_single_rule_prompt, h46a_system_prompt_for_domain, json_schema_for_x45_domain,
    sansio_system_prompt, shared_x45_training_system_prompt, system_prompt_for_x45_domain,
};
pub use overlap_audit::X45OverlapAudit;
pub use packet_norm::{
    AliasExtractionPolicy, NormalizedEvidence, PacketNormPolicy, ProvenanceHeaderPolicy,
    format_normalized_world_prompt, format_normalized_world_prompt_with_policy,
    normalize_turn_candidates, normalize_turn_candidates_with_policy, retrieve_and_normalize_world,
    retrieve_and_normalize_world_with_policy,
};
pub use sansio_swe::{
    SansIoGradeResult, SansIoSplit, SansIoTask, all_sansio_tasks, check_sansio_purity,
    extract_fn_implementation, grade_sansio_rust_code, holdout_sansio_tasks,
    parameterized_train_examples, train_sansio_tasks,
};
pub use score::score_x45_study;
pub use score_helpers::{X45ArmEvalSummary, X45ScoreSplit, X45StudyReport};
pub use train_export::{X45TrainDataset, X45TrainExample, X45TrainManifest, export_x45_train};
pub use worlds_x45::{
    generate_train_fit128_worlds, generate_train_holdout128_worlds, generate_train_worlds896,
};
