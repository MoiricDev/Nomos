//! Unified Frozen-Proof and anti-gaming slice verifier (`cargo xtask verify-slice`).
//!
//! Runs the non-subprocess verification gates (`check-trust-boundary`,
//! `capabilities check`, `check-test-hygiene`, `fuzz`) plus diff-scoped
//! mutation verification (`mutants diff --base <ref>`) and produces a single
//! structured JSON report (ADR 0033 §5).

use std::alloc::System;
use std::path::Path;

use serde::Serialize;
use stats_alloc::StatsAlloc;

use crate::{capabilities, fuzz, hygiene, mutants_diff, trust};

/// Combined report from `cargo xtask verify-slice --base <ref>`.
#[derive(Debug, Serialize)]
pub struct SliceVerifyReport {
    /// Merge-base reference checked against `HEAD`.
    pub base: String,
    /// Number of commits verified by `check-trust-boundary`.
    pub trust_commits_checked: usize,
    /// Number of trust-boundary violations.
    pub trust_violations: usize,
    /// Number of capability-registry violations (including missing `SM-*` anchors).
    pub capability_violations: usize,
    /// Number of static test-hygiene violations.
    pub hygiene_violations: usize,
    /// Number of fuzzing, `cover` vacuity, or allocation-budget violations.
    pub fuzz_violations: usize,
    /// Number of diff-scoped mutants evaluated on `[implementation]` changes.
    pub diff_mutants_evaluated: usize,
    /// Number of unexcused surviving diff mutants.
    pub diff_mutants_survived: usize,
    /// Explicit record of what `verify-slice` leaves to full CI (`mutants semantic` + Debian suites).
    pub unchecked: &'static str,
}

impl SliceVerifyReport {
    /// Returns `true` when every gate in the slice verification chain passed.
    pub const fn passed(&self) -> bool {
        self.trust_violations == 0
            && self.capability_violations == 0
            && self.hygiene_violations == 0
            && self.fuzz_violations == 0
            && self.diff_mutants_survived == 0
    }
}

/// Executes the unified slice verification pipeline under `root` against `base`.
pub fn run(
    root: &Path,
    base: &str,
    fuzz_iterations: usize,
    diff_limit: usize,
    alloc: Option<&'static StatsAlloc<System>>,
) -> Result<(SliceVerifyReport, Vec<String>), String> {
    let mut errors = Vec::new();

    let trust_rep = trust::check(root, base, false)?;
    for v in trust_rep.violations() {
        errors.push(format!("UNDECLARED {v}"));
    }

    let cap_rep = capabilities::check(root)?;
    for v in &cap_rep.violations {
        errors.push(v.to_string());
    }

    let hyg_rep = hygiene::check(root)?;
    for v in &hyg_rep.violations {
        errors.push(v.to_string());
    }

    let fuzz_rep = fuzz::run(root, None, fuzz_iterations, false, alloc)?;
    for v in &fuzz_rep.violations {
        errors.push(v.to_string());
    }

    let diff_target = std::env::var("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| root.join("target/diff-mutants"));
    let diff_rep = mutants_diff::run(root, base, diff_limit, &diff_target)?;
    for row in &diff_rep.rows {
        if row.outcome == mutants_diff::DiffOutcome::Survived {
            errors.push(row.to_string());
        }
    }

    let summary = SliceVerifyReport {
        base: base.to_owned(),
        trust_commits_checked: trust_rep.commits_checked(),
        trust_violations: trust_rep.violations().len(),
        capability_violations: cap_rep.violations.len(),
        hygiene_violations: hyg_rep.violations.len(),
        fuzz_violations: fuzz_rep.violations.len(),
        diff_mutants_evaluated: diff_rep.mutants_evaluated,
        diff_mutants_survived: diff_rep.survived,
        unchecked: "full workspace `cargo xtask mutants semantic` and root Debian container suites run in CI (`ci/check` and `ci/debian*`)",
    };

    Ok((summary, errors))
}
