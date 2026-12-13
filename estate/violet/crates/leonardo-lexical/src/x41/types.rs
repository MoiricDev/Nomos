//! Serializable artifact DTOs shared between Blade GPU runner and `score-x41`.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

use crate::admission::FrozenAdmission;
use crate::b0_lexical::FrozenDraft;
use crate::benchmark::Split;
use crate::x41::quotient::QuotientOutcome;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41RawDraft {
    pub draft_index: usize,
    pub temperature: f64,
    pub seed: u64,
    pub draft: FrozenDraft,
    pub admission: FrozenAdmission,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41JudgeReply {
    pub called: bool,
    pub system_prompt: String,
    pub user_prompt: String,
    pub candidate_order: Vec<usize>,
    pub raw_output: String,
    pub parsed_choice: Option<String>,
    pub latency_ms: f64,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41SingleCaseRecord {
    pub cluster_id: String,
    pub draft: FrozenDraft,
    pub admission: FrozenAdmission,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41SingleArmFile {
    pub schema: String,
    pub split: Split,
    pub arm_id: String,
    pub model_id: String,
    pub weights_sha256: String,
    pub uqff_sha256: String,
    pub prompts_sha256: String,
    pub deadline_ms: u64,
    pub cases: Vec<X41SingleCaseRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41MenuCaseRecord {
    pub cluster_id: String,
    pub drafts: Vec<X41RawDraft>,
    pub quotient: QuotientOutcome,
    pub judge: Option<X41JudgeReply>,
    pub menu_wall_ms: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct X41MenuArmFile {
    pub schema: String,
    pub split: Split,
    pub arm_id: String,
    pub model_id: String,
    pub weights_sha256: String,
    pub uqff_sha256: String,
    pub prompts_sha256: String,
    pub deadline_ms: u64,
    pub cases: Vec<X41MenuCaseRecord>,
}
