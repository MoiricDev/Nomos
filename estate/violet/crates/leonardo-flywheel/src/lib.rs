//! Pure-Rust Study X-37 Contrastive `(Accept, ViolationReport)` Flywheel:
//! Candle CUDA/CPU Qwen2 + F32 LoRA trainer and native bounded gate-guided runner.
#![forbid(unsafe_code)]

pub mod archive_receipt;
pub mod eval_ladder;
pub mod eval_ladder_backends;
pub mod eval_ladder_candle;
pub mod eval_ladder_dcoder;
pub mod eval_ladder_mistral;
pub mod eval_ladder_native;
pub mod eval_ladder_parse;
pub mod eval_ladder_report;
pub mod eval_ladder_score;
pub mod eval_ladder_score_alt;
pub mod eval_ladder_score_helpers;
pub mod hle_eval;
pub mod hle_grade;
pub mod http_client;
pub mod lora;
pub mod mistral_srv;
pub mod qwen2;
pub mod qwen2_merge;
pub mod runner;
mod runner_assets;
pub mod runner_x39;
pub mod runner_x41;
pub mod runner_x43;
pub mod runner_x44;
pub mod runner_x44_study;
pub mod runner_x45;
pub mod sys_metrics;
pub mod train;
pub mod train_data;
pub mod wsp;
pub mod x41_manifest;
pub mod x41_srv;
pub mod x47_eval_gates;
mod x47_eval_p4;
pub mod x47_eval_types;
pub mod x47_few_shot;
pub mod x47_gate_sim;
pub mod x50;

#[cfg(test)]
mod tests;
