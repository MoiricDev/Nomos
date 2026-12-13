//! Pure-Rust Colab L4/A100/H100 Candle CUDA Contrastive Flywheel LoRA trainer for Study X-39.
//! Zero `unsafe`, zero `z3`, zero `rusqlite`, supporting generalized Qwen2 configs (`0.5B` & `1.5B+`).
#![forbid(unsafe_code)]

pub mod data;
pub mod hf_pull;
pub mod lora;
pub mod qwen2;
pub mod qwen2_gen;
pub mod qwen2_merge;
pub mod reward;
pub mod rloo;
pub mod train;

#[cfg(test)]
mod tests;
