#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

#[cfg(test)]
extern crate std;

pub mod auth;
pub mod cli;
pub mod cli_secrets;
pub mod dag;
pub mod hash;
mod propagation;
pub mod recovery;
mod scheduler;
pub mod topology;
mod transitions;
pub mod types;

/// Unified `#![no_std]` zero-alloc PSI/cgroup governor delegated directly to `nomos-core`.
pub use nomos_core::governor;

pub mod engine {
    pub use crate::dag::*;
    pub use crate::hash::*;
    pub use crate::types::*;
}

pub use petgraph::stable_graph::{NodeIndex, StableDiGraph};
