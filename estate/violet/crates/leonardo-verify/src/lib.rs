//! Trusted verification engines, proof checkers, SMT/Boolean differential ceremony, and SQLite commit store.

pub mod bitemporal;
pub mod ceremony;
pub mod circuit;
pub mod kb_ablation;
pub mod problem;
pub mod reducer;
pub mod sat_checker;
pub mod store;
pub mod support;
pub mod z3_adapter;
pub mod z3_pool;

use std::fmt;

use leonardo_core::ViolationReport;

#[derive(Debug)]
pub enum VerifyError {
    InvalidInput(String),
    SolverFailure(String),
    ProofRejected(String),
    Violation(ViolationReport),
    Sqlite(String),
    ExternalTool(String),
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
            Self::SolverFailure(msg) => write!(f, "solver error: {msg}"),
            Self::ProofRejected(msg) => write!(f, "proof rejected: {msg}"),
            Self::Violation(rep) => write!(f, "violation ({:?}): {}", rep.kind, rep.message),
            Self::Sqlite(msg) => write!(f, "sqlite commit error: {msg}"),
            Self::ExternalTool(msg) => write!(f, "external tool error: {msg}"),
        }
    }
}

impl std::error::Error for VerifyError {}

impl From<rusqlite::Error> for VerifyError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err.to_string())
    }
}

pub type VerifyResult<T> = Result<T, VerifyError>;
