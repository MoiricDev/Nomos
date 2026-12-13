//! Study X-41: Equivalence-Quotient Menu Selection (`(Q_+, Q_-)` + `BoolProjection`),
//! Deterministic AST/Witness Back-Translation, and Branch-Frozen Dialogic Witness Evaluation.
#![forbid(unsafe_code)]

pub mod backtrans;
pub mod diagnostics;
pub mod dialogic;
pub mod eval;
pub mod quotient;
pub mod selector;
pub mod types;

pub use backtrans::{
    ast_complexity, format_witness_judge_prompt, lexical_coverage_score, render_cir_english,
    render_witness_english, witness_judge_json_schema,
};
pub use diagnostics::{
    SelectorRecoveryStats, X41MenuDiagnostics, clopper_pearson_upper_95, compute_menu_diagnostics,
};
pub use dialogic::{DialogicQueryPlan, DialogicTrace, freeze_dialogic_plan, score_frozen_dialogic};
pub use eval::{
    X41ArmSummary, X41ClusterScore, X41Report, score_selection_against_cluster, summarize_arm,
};
pub use quotient::{
    AbstainVoteSummary, QuotientClass, QuotientOutcome, SeparatingWitness, quotient_menu_case,
    should_invoke_witness_judge,
};
pub use selector::{
    FrozenSelection, SelectorKind, parse_judge_choice, select_from_quotient,
    single_record_to_selection,
};
pub use types::{
    X41JudgeReply, X41MenuArmFile, X41MenuCaseRecord, X41RawDraft, X41SingleArmFile,
    X41SingleCaseRecord,
};
