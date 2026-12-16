//! Library modules for `nomos-xtask` verifiers, fuzzing, MCP grounding, and Jujutsu tooling.

pub mod capabilities;
pub mod change_template;
pub mod fuzz;
pub mod hygiene;
pub mod jj_setup;
pub mod mutants_diff;
pub mod schema;
#[cfg(test)]
mod scratch;
pub mod tooling_mcp;
pub mod trust;
pub mod verify_slice;
