//! Diff-scoped boundary and logic mutation verifier (ADR 0033 §4).
//!
//! `cargo xtask mutants diff --base <ref> [--limit <k>]` inspects changed
//! executable lines in `[implementation]` Rust sources since `<ref>`, ignoring
//! comments, string literals, attributes, and `#[cfg(test)]` blocks. For each
//! candidate line it generates deterministic boundary and logic mutants
//! (`==`/`!=`, `<=`/`<`, `>=`/`>`, `&&`/`||`, `true`/`false`), computes a
//! content-addressed identifier `DM-<sha256[..12]>`, and runs the owning crate's
//! library and integration tests inside a scratch copy of the workspace.
//!
//! No score threshold exists (ADR 0015 §8): every viable evaluated mutant must
//! either be `caught` or carry an `equivalent` / `excluded` entry with a
//! non-empty rationale in `verification/equivalent-mutants.toml`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::hygiene::strip_comments_and_strings;
use crate::trust::{self, Class};

/// Default path to the equivalent/excluded diff-mutant ledger.
pub const EQUIVALENT_PATH: &str = "verification/equivalent-mutants.toml";

/// Default cap on evaluated diff mutants per invocation (`0` means unbounded).
pub const DEFAULT_DIFF_LIMIT: usize = 64;

/// Outcome of one diff-scoped syntactic mutant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiffOutcome {
    /// At least one test in the owning crate failed.
    Caught,
    /// All tests in the owning crate passed and no excuse exists.
    Survived,
    /// The mutated crate did not compile.
    Unviable,
    /// Matched an `equivalent` or `excluded` disposition in `equivalent-mutants.toml`.
    Excused,
}

/// One generated diff mutant and its evaluation result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiffMutantRow {
    /// Content-addressed mutant ID (`DM-<12-hex>`).
    pub id: String,
    /// Owning Cargo package name.
    pub package: String,
    /// Repository-relative file path.
    pub file: String,
    /// 1-based line number in `HEAD`.
    pub line: usize,
    /// Mutation operator label.
    pub operator: String,
    /// Trimmed original source line.
    pub original: String,
    /// Trimmed mutated source line.
    pub mutated: String,
    /// Evaluation outcome.
    pub outcome: DiffOutcome,
}

impl fmt::Display for DiffMutantRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tag = match self.outcome {
            DiffOutcome::Caught => "CAUGHT",
            DiffOutcome::Survived => "SURVIVED [diff-mutant-survived]",
            DiffOutcome::Unviable => "UNVIABLE",
            DiffOutcome::Excused => "EXCUSED",
        };
        write!(
            f,
            "{tag} {} ({}) {}:{} `{}` -> `{}`",
            self.id, self.operator, self.file, self.line, self.original, self.mutated
        )
    }
}

/// Summary report returned by `cargo xtask mutants diff`.
#[derive(Debug, Serialize)]
pub struct DiffMutantReport {
    /// Merge-base reference compared against `HEAD`.
    pub base: String,
    /// Total candidate mutants discovered across changed implementation lines.
    pub mutants_generated: usize,
    /// Number of mutants evaluated (bounded by `limit` when non-zero).
    pub mutants_evaluated: usize,
    /// Number of candidate mutants left unevaluated due to `limit`.
    pub untested_due_to_limit: usize,
    /// Count of `caught` mutants.
    pub caught: usize,
    /// Count of `unviable` mutants.
    pub unviable: usize,
    /// Count of `excused` mutants.
    pub excused: usize,
    /// Count of unexcused `survived` mutants.
    pub survived: usize,
    /// Detailed per-mutant rows.
    pub rows: Vec<DiffMutantRow>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct EquivalentLedger {
    #[serde(default)]
    excused: Vec<ExcusedEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExcusedEntry {
    id: String,
    disposition: String,
    reason: String,
}

#[derive(Clone)]
struct Candidate {
    id: String,
    package: String,
    rel_file: String,
    line_no: usize,
    operator: &'static str,
    original_line: String,
    mutated_line: String,
}

const OPERATORS: &[(&str, &str, &str)] = &[
    ("eq-to-ne", " == ", " != "),
    ("ne-to-eq", " != ", " == "),
    ("le-to-lt", " <= ", " < "),
    ("ge-to-gt", " >= ", " > "),
    ("and-to-or", " && ", " || "),
    ("or-to-and", " || ", " && "),
    ("true-to-false", " true", " false"),
    ("false-to-true", " false", " true"),
];

/// Runs diff-scoped mutation verification against `base` under `root`.
pub fn run(
    root: &Path,
    base: &str,
    limit: usize,
    target_dir: &Path,
) -> Result<DiffMutantReport, String> {
    let ledger = load_ledger(&root.join(EQUIVALENT_PATH))?;
    let changed = changed_lines_since(root, base)?;
    if changed.is_empty() {
        return Ok(DiffMutantReport {
            base: base.to_owned(),
            mutants_generated: 0,
            mutants_evaluated: 0,
            untested_due_to_limit: 0,
            caught: 0,
            unviable: 0,
            excused: 0,
            survived: 0,
            rows: Vec::new(),
        });
    }

    let paths: Vec<String> = changed.keys().cloned().collect();
    let classes: BTreeMap<String, Class> =
        trust::classify_paths(root, &paths)?.into_iter().collect();

    let mut candidates = Vec::new();
    for (rel_file, line_set) in &changed {
        if classes.get(rel_file).copied() != Some(Class::Implementation) {
            continue;
        }
        if !rel_file.ends_with(".rs") {
            continue;
        }
        // Traits in `crates/ports/` carry contracts without executable domain branches.
        if rel_file.starts_with("crates/ports/") {
            continue;
        }
        let Some(package) = owning_package(root, rel_file)? else {
            continue;
        };
        let full = root.join(rel_file);
        if !full.is_file() {
            continue;
        }
        let src = std::fs::read_to_string(&full).map_err(|e| format!("{}: {e}", full.display()))?;
        collect_file_candidates(rel_file, &package, &src, line_set, &mut candidates);
    }

    let mutants_generated = candidates.len();
    let selected: Vec<Candidate> = if limit == 0 || candidates.len() <= limit {
        candidates
    } else {
        candidates.into_iter().take(limit).collect()
    };
    let untested_due_to_limit = mutants_generated.saturating_sub(selected.len());

    if selected.is_empty() {
        return Ok(DiffMutantReport {
            base: base.to_owned(),
            mutants_generated,
            mutants_evaluated: 0,
            untested_due_to_limit: 0,
            caught: 0,
            unviable: 0,
            excused: 0,
            survived: 0,
            rows: Vec::new(),
        });
    }

    let scratch = prepare_scratch_workspace(root)?;
    let result = evaluate_candidates(&scratch, target_dir, &selected, &ledger);
    let _ = std::fs::remove_dir_all(&scratch);
    let rows = result?;

    let mut caught = 0usize;
    let mut unviable = 0usize;
    let mut excused = 0usize;
    let mut survived = 0usize;
    for r in &rows {
        match r.outcome {
            DiffOutcome::Caught => caught += 1,
            DiffOutcome::Unviable => unviable += 1,
            DiffOutcome::Excused => excused += 1,
            DiffOutcome::Survived => survived += 1,
        }
    }

    Ok(DiffMutantReport {
        base: base.to_owned(),
        mutants_generated,
        mutants_evaluated: rows.len(),
        untested_due_to_limit,
        caught,
        unviable,
        excused,
        survived,
        rows,
    })
}

fn load_ledger(path: &Path) -> Result<BTreeSet<String>, String> {
    if !path.is_file() {
        return Ok(BTreeSet::new());
    }
    let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let parsed: EquivalentLedger =
        toml::from_str(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut ids = BTreeSet::new();
    for entry in parsed.excused {
        if !matches!(entry.disposition.as_str(), "equivalent" | "excluded") {
            return Err(format!(
                "{}: invalid disposition `{}` for `{}` (expected `equivalent` or `excluded`)",
                path.display(),
                entry.disposition,
                entry.id
            ));
        }
        if entry.reason.trim().is_empty() {
            return Err(format!(
                "{}: excused mutant `{}` requires a non-empty `reason`",
                path.display(),
                entry.id
            ));
        }
        ids.insert(entry.id);
    }
    Ok(ids)
}

fn changed_lines_since(
    root: &Path,
    base: &str,
) -> Result<BTreeMap<String, BTreeSet<usize>>, String> {
    let mb = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["merge-base", base, "HEAD"])
        .output()
        .map_err(|e| format!("git merge-base: {e}"))?;
    if !mb.status.success() {
        return Err(format!(
            "cannot resolve merge-base with `{base}`: {}",
            String::from_utf8_lossy(&mb.stderr).trim()
        ));
    }
    let merge_base = String::from_utf8_lossy(&mb.stdout).trim().to_owned();

    let diff = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "diff",
            "--unified=0",
            "--no-color",
            &merge_base,
            "HEAD",
            "--",
            "*.rs",
        ])
        .output()
        .map_err(|e| format!("git diff: {e}"))?;
    if !diff.status.success() {
        return Err(format!(
            "git diff failed: {}",
            String::from_utf8_lossy(&diff.stderr).trim()
        ));
    }

    let text = String::from_utf8_lossy(&diff.stdout);
    Ok(parse_unified_zero_diff(&text))
}

fn parse_unified_zero_diff(diff: &str) -> BTreeMap<String, BTreeSet<usize>> {
    let mut map: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut current_file: Option<String> = None;

    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            current_file = Some(rest.trim().to_owned());
        } else if line.starts_with("+++ /dev/null") {
            current_file = None;
        } else if let Some(hunk) = line.strip_prefix("@@ ")
            && let Some(file) = &current_file
            && let Some(plus_pos) = hunk.find('+')
        {
            let after_plus = &hunk[plus_pos + 1..];
            let range_part = after_plus.split_whitespace().next().unwrap_or("");
            let (start_str, count_str) = range_part.split_once(',').unwrap_or((range_part, "1"));
            if let (Ok(start), Ok(count)) = (start_str.parse::<usize>(), count_str.parse::<usize>())
                && count > 0
            {
                let entry = map.entry(file.clone()).or_default();
                for ln in start..(start + count) {
                    entry.insert(ln);
                }
            }
        }
    }
    map
}

fn owning_package(root: &Path, rel_file: &str) -> Result<Option<String>, String> {
    let mut cur = root.join(rel_file);
    while let Some(parent) = cur.parent() {
        if parent == root {
            break;
        }
        let manifest = parent.join("Cargo.toml");
        if manifest.is_file() {
            let raw = std::fs::read_to_string(&manifest)
                .map_err(|e| format!("{}: {e}", manifest.display()))?;
            let val: toml::Value =
                toml::from_str(&raw).map_err(|e| format!("{}: {e}", manifest.display()))?;
            if let Some(name) = val
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(toml::Value::as_str)
            {
                return Ok(Some(name.to_owned()));
            }
        }
        cur = parent.to_path_buf();
    }
    Ok(None)
}

fn collect_file_candidates(
    rel_file: &str,
    package: &str,
    src: &str,
    changed_lines: &BTreeSet<usize>,
    out: &mut Vec<Candidate>,
) {
    let stripped = strip_comments_and_strings(src);
    let test_lines = cfg_test_line_numbers(&stripped);
    let orig_lines: Vec<&str> = src.lines().collect();
    let stripped_lines: Vec<&str> = stripped.lines().collect();

    for &line_no in changed_lines {
        if line_no == 0 || line_no > orig_lines.len() || test_lines.contains(&line_no) {
            continue;
        }
        let orig = orig_lines[line_no - 1];
        let clean = stripped_lines.get(line_no - 1).copied().unwrap_or("");
        let clean_trim = clean.trim();
        if clean_trim.is_empty()
            || clean_trim.starts_with("#[")
            || clean_trim.starts_with("const ")
            || clean_trim.starts_with("pub const ")
            || clean_trim.starts_with("static ")
        {
            continue;
        }

        for &(op_name, from_tok, to_tok) in OPERATORS {
            if let Some(byte_idx) = clean.find(from_tok) {
                // Verify the exact slice matches in `orig` (not inside a macro/string discrepancy).
                if orig.get(byte_idx..byte_idx + from_tok.len()) != Some(from_tok) {
                    continue;
                }
                let mut mutated = String::with_capacity(orig.len() + 4);
                mutated.push_str(&orig[..byte_idx]);
                mutated.push_str(to_tok);
                mutated.push_str(&orig[byte_idx + from_tok.len()..]);
                let id = mutant_id(rel_file, op_name, orig, &mutated);
                out.push(Candidate {
                    id,
                    package: package.to_owned(),
                    rel_file: rel_file.to_owned(),
                    line_no,
                    operator: op_name,
                    original_line: orig.to_owned(),
                    mutated_line: mutated,
                });
            }
        }
    }
}

fn mutant_id(rel_file: &str, op: &str, orig: &str, mutated: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(rel_file.as_bytes());
    hasher.update(b"\n");
    hasher.update(op.as_bytes());
    hasher.update(b"\n");
    hasher.update(orig.trim().as_bytes());
    hasher.update(b"\n");
    hasher.update(mutated.trim().as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(15);
    hex.push_str("DM-");
    for b in &digest[..6] {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

fn cfg_test_line_numbers(stripped: &str) -> BTreeSet<usize> {
    let mut set = BTreeSet::new();
    let lines: Vec<&str> = stripped.lines().collect();
    let mut idx = 0usize;
    while idx < lines.len() {
        let trimmed = lines[idx].trim();
        if trimmed.starts_with("#[cfg(test)]") {
            set.insert(idx + 1);
            let mut brace_depth = 0isize;
            let mut saw_open = false;
            let mut j = idx + 1;
            while j < lines.len() {
                set.insert(j + 1);
                for b in lines[j].bytes() {
                    if b == b'{' {
                        brace_depth += 1;
                        saw_open = true;
                    } else if b == b'}' {
                        brace_depth -= 1;
                    }
                }
                if saw_open && brace_depth <= 0 {
                    idx = j + 1;
                    break;
                }
                if !saw_open && lines[j].trim().ends_with(';') {
                    idx = j + 1;
                    break;
                }
                j += 1;
            }
            if j >= lines.len() {
                break;
            }
            continue;
        }
        idx += 1;
    }
    set
}

fn prepare_scratch_workspace(root: &Path) -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let scratch =
        std::env::temp_dir().join(format!("nomos-diff-mutants-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;

    for item in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        ".cargo",
        "crates",
        "tests",
    ] {
        let src = root.join(item);
        if src.exists() {
            copy_tree(&src, &scratch.join(item))?;
        }
    }
    Ok(scratch)
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    if src.is_dir() {
        if src
            .file_name()
            .is_some_and(|n| n == "target" || n == ".git" || n == ".jj")
        {
            return Ok(());
        }
        std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        for entry in std::fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_tree(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(src, dst)
            .map_err(|e| format!("{} -> {}: {e}", src.display(), dst.display()))?;
    }
    Ok(())
}

fn evaluate_candidates(
    scratch: &Path,
    target_dir: &Path,
    candidates: &[Candidate],
    excused_ids: &BTreeSet<String>,
) -> Result<Vec<DiffMutantRow>, String> {
    let mut rows = Vec::with_capacity(candidates.len());

    for cand in candidates {
        if excused_ids.contains(&cand.id) {
            rows.push(DiffMutantRow {
                id: cand.id.clone(),
                package: cand.package.clone(),
                file: cand.rel_file.clone(),
                line: cand.line_no,
                operator: cand.operator.to_owned(),
                original: cand.original_line.trim().to_owned(),
                mutated: cand.mutated_line.trim().to_owned(),
                outcome: DiffOutcome::Excused,
            });
            continue;
        }

        let target_file = scratch.join(&cand.rel_file);
        let original_text = std::fs::read_to_string(&target_file)
            .map_err(|e| format!("{}: {e}", target_file.display()))?;
        let mutated_text = replace_single_line(&original_text, cand.line_no, &cand.mutated_line);
        std::fs::write(&target_file, &mutated_text)
            .map_err(|e| format!("{}: {e}", target_file.display()))?;

        let outcome = run_package_tests(scratch, target_dir, &cand.package);

        // Always restore original file before handling result.
        std::fs::write(&target_file, &original_text)
            .map_err(|e| format!("restore {}: {e}", target_file.display()))?;

        rows.push(DiffMutantRow {
            id: cand.id.clone(),
            package: cand.package.clone(),
            file: cand.rel_file.clone(),
            line: cand.line_no,
            operator: cand.operator.to_owned(),
            original: cand.original_line.trim().to_owned(),
            mutated: cand.mutated_line.trim().to_owned(),
            outcome: outcome?,
        });
    }

    Ok(rows)
}

fn replace_single_line(src: &str, line_no: usize, replacement: &str) -> String {
    let mut out = String::with_capacity(src.len() + 16);
    for (idx, line) in src.lines().enumerate() {
        if idx + 1 == line_no {
            out.push_str(replacement);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn run_package_tests(
    scratch: &Path,
    target_dir: &Path,
    package: &str,
) -> Result<DiffOutcome, String> {
    let manifest = scratch.join("Cargo.toml");
    let build = Command::new("cargo")
        .arg("test")
        .arg("--manifest-path")
        .arg(&manifest)
        .arg("-p")
        .arg(package)
        .args(["--lib", "--tests", "--no-run", "--locked"])
        .env("CARGO_TARGET_DIR", target_dir)
        .env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .output()
        .map_err(|e| format!("cargo test --no-run: {e}"))?;
    if !build.status.success() {
        return Ok(DiffOutcome::Unviable);
    }

    let test_run = Command::new("cargo")
        .arg("test")
        .arg("--manifest-path")
        .arg(&manifest)
        .arg("-p")
        .arg(package)
        .args(["--lib", "--tests", "--locked"])
        .env("CARGO_TARGET_DIR", target_dir)
        .env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .output()
        .map_err(|e| format!("cargo test: {e}"))?;

    if test_run.status.success() {
        Ok(DiffOutcome::Survived)
    } else {
        Ok(DiffOutcome::Caught)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_zero_diff_parses_single_and_multi_line_hunks() {
        let diff = "\
diff --git a/crates/core/nomos-core/src/lib.rs b/crates/core/nomos-core/src/lib.rs
--- a/crates/core/nomos-core/src/lib.rs
+++ b/crates/core/nomos-core/src/lib.rs
@@ -10,0 +11 @@
+    if x == 1 {
@@ -20,2 +22,3 @@
+    let ok = a && b;
+    if ok <= c {
+    }
";
        let parsed = parse_unified_zero_diff(diff);
        let lines = parsed
            .get("crates/core/nomos-core/src/lib.rs")
            .expect("file");
        let expected: BTreeSet<usize> = [11, 22, 23, 24].into_iter().collect();
        assert_eq!(lines, &expected);
    }

    #[test]
    fn candidate_collection_skips_cfg_test_comments_and_strings() {
        let src = "\
pub fn gate(x: u32, flag: bool) -> bool {
    // comment with x == 99 && true
    let label = \"x == 1 && true\";
    let _ = label;
    x >= 10 && flag
}

#[cfg(test)]
mod tests {
    #[test]
    fn check() {
        assert!(super::gate(10, true) == true);
    }
}
";
        let changed: BTreeSet<usize> = (1..=14).collect();
        let mut cands = Vec::new();
        collect_file_candidates(
            "crates/core/nomos-core/src/gate.rs",
            "nomos-core",
            src,
            &changed,
            &mut cands,
        );
        // Only line 5 (`x >= 10 && flag`) is executable non-test code (`ge-to-gt` and `and-to-or`).
        assert_eq!(
            cands.len(),
            2,
            "{:?}",
            cands
                .iter()
                .map(|c| (c.line_no, c.operator))
                .collect::<Vec<_>>()
        );
        assert!(cands.iter().all(|c| c.line_no == 5));
        assert!(
            cands
                .iter()
                .all(|c| c.id.starts_with("DM-") && c.id.len() == 15)
        );
    }

    #[test]
    fn equivalent_ledger_rejects_empty_reason_and_unknown_disposition() {
        let dir = std::env::temp_dir().join(format!("nomos-eq-ledger-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let bad_reason = dir.join("empty.toml");
        std::fs::write(
            &bad_reason,
            "[[excused]]\nid = \"DM-001122334455\"\ndisposition = \"equivalent\"\nreason = \"   \"\n",
        )
        .expect("write");
        assert!(load_ledger(&bad_reason).is_err());

        let bad_disp = dir.join("disp.toml");
        std::fs::write(
            &bad_disp,
            "[[excused]]\nid = \"DM-001122334455\"\ndisposition = \"waived\"\nreason = \"text\"\n",
        )
        .expect("write");
        assert!(load_ledger(&bad_disp).is_err());

        let valid = dir.join("valid.toml");
        std::fs::write(
            &valid,
            "[[excused]]\nid = \"DM-001122334455\"\ndisposition = \"equivalent\"\nreason = \"saturating guard at 0\"\n",
        )
        .expect("write");
        let loaded = load_ledger(&valid).expect("valid ledger");
        assert!(loaded.contains("DM-001122334455"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
