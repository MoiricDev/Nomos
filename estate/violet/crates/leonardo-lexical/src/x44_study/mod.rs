//! Study X-44 full evaluation suite: 4-domain `SpecFrameDescriptor` registry,
//! 12 balanced algebraic archetypes, matched `N = 1,536` `Direct-DNF` vs `SurfaceIR`
//! training exporter, `32`-calib + `256`-confirm multi-session bitemporal worlds,
//! bounded persistent retrieval, and 6-contrast simultaneous Clopper-Pearson scorer.
#![forbid(unsafe_code)]

pub mod archetypes;
pub mod export;
pub mod frames;
pub mod retrieval;
pub mod score;
pub mod stats;
pub mod train_export;
pub mod worlds;

pub use archetypes::{ARCHETYPE_COUNT, ARCHETYPE_NAMES, ArchetypeInstance, ArchetypeParams, build_archetype};
pub use export::{
    RetrieverSubsetMetrics, X44StudyPromptCase, X44StudyPromptsDoc, X44StudySanityReceipt,
    X44WorldsManifest, export_x44_worlds, run_x44_study_sanity,
};
pub use frames::{
    StudyDomain, StudyRepresentation, direct_dnf_json_schema_for_descriptor, format_rule_user_prompt,
    json_schema_for_domain, parse_direct_dnf_for_descriptor, serialize_direct_dnf_wire,
    shared_training_system_prompt, system_prompt_for_domain,
};
pub use retrieval::{RetrievalMode, WorldRetrievalOutput, WorldRetrievalSummary, retrieve_world_sessions};
pub use score::{
    X44_STUDY_ARMS, X44ArmEvalSummary, X44NominationDoc, X44PromotionGate, X44ScoreSplit,
    X44ShadowF185Summary, X44StudyReport, score_x44_study,
};
pub use stats::{
    FAMILYWISE_ALPHA, PER_PROPORTION_ALPHA, SIMULTANEOUS_PROPORTION_COUNT, X44PairedContrast,
    clopper_pearson_interval, evaluate_paired_contrast, exact_one_sided_sign_test, p95_latency_ms,
};
pub use train_export::{
    X44OverlapAudit, X44TrainDataset, X44TrainExample, X44TrainManifest, export_x44_train,
};
pub use worlds::{
    WorldFrameCollisionSpec, X44World, X44WorldKind, X44WorldSubset, default_authority_policy,
    generate_calib32_worlds, generate_confirm256_worlds,
};
