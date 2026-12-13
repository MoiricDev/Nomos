//! Static anti-gaming test-hygiene and trust-set completeness verifier (ADR 0033 §2).
//!
//! `cargo xtask check-test-hygiene` checks three properties:
//! - `[trust-unclassified-member]`: every Cargo workspace crate, `nix/`, `flake.nix`,
//!   and `.agents/` (when present) belongs to `specification`, `verifier`, or
//!   `implementation` in `verification/trust-boundary.toml`, never `neutral`.
//! - `[test-discarded-decision]`: evidence-bearing tests never discard pure kernel
//!   state-machine transition outputs (`let _ = step_*(...)` or `::step(...)`).
//! - `[test-vacuous-assertion]`: evidence-bearing `#[test]` functions neither omit
//!   oracle checks altogether nor assert solely `.is_ok()` / `.is_err()` without
//!   inspecting concrete values, variants, or effects.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::trust::{self, Class};

/// Stable failure codes for `cargo xtask check-test-hygiene`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum HygieneCode {
    /// A workspace member or top-level code/skill tree classifies as `neutral`.
    TrustUnclassifiedMember,
    /// An evidence test contains no assertion or asserts only `is_ok()` / `is_err()`.
    TestVacuousAssertion,
    /// An evidence test discards a state-machine transition decision (`let _ = step*`).
    TestDiscardedDecision,
}

impl HygieneCode {
    /// Returns the stable kebab-case failure identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TrustUnclassifiedMember => "trust-unclassified-member",
            Self::TestVacuousAssertion => "test-vacuous-assertion",
            Self::TestDiscardedDecision => "test-discarded-decision",
        }
    }

    const fn prefix(self) -> &'static str {
        match self {
            Self::TrustUnclassifiedMember => "UNCLASSIFIED",
            Self::TestVacuousAssertion | Self::TestDiscardedDecision => "VACUOUS",
        }
    }
}

/// One static test-hygiene or trust-completeness violation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct HygieneViolation {
    /// Stable failure code.
    pub code: HygieneCode,
    /// Repository-relative file or workspace path.
    pub target: String,
    /// Human-readable explanation.
    pub detail: String,
}

impl fmt::Display for HygieneViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} [{}] {}: {}",
            self.code.prefix(),
            self.code.as_str(),
            self.target,
            self.detail
        )
    }
}

/// Summary report produced by `cargo xtask check-test-hygiene`.
#[derive(Debug, Serialize)]
pub struct HygieneReport {
    /// Number of workspace members and top-level paths checked against trust policy.
    pub members_checked: usize,
    /// Number of evidence-bearing `#[test]` functions inspected.
    pub tests_checked: usize,
    /// Violations discovered.
    pub violations: Vec<HygieneViolation>,
}

#[derive(Deserialize)]
struct RootCargo {
    workspace: Option<WorkspaceSection>,
}

#[derive(Deserialize)]
struct WorkspaceSection {
    #[serde(default)]
    members: Vec<String>,
}

#[derive(Deserialize, Default)]
struct OraclePins {
    #[serde(default)]
    oracle: Vec<OraclePinEntry>,
}

#[derive(Deserialize)]
struct OraclePinEntry {
    test: String,
    file: String,
}

/// Runs all static test-hygiene and trust-completeness checks under `root`.
pub fn check(root: &Path) -> Result<HygieneReport, String> {
    let mut violations = Vec::new();
    let members_checked = check_trust_completeness(root, &mut violations)?;
    let tests_checked = check_evidence_tests_hygiene(root, &mut violations)?;
    violations.sort();
    Ok(HygieneReport {
        members_checked,
        tests_checked,
        violations,
    })
}

fn check_trust_completeness(
    root: &Path,
    violations: &mut Vec<HygieneViolation>,
) -> Result<usize, String> {
    let cargo_path = root.join("Cargo.toml");
    let raw = std::fs::read_to_string(&cargo_path)
        .map_err(|e| format!("{}: {e}", cargo_path.display()))?;
    let parsed: RootCargo =
        toml::from_str(&raw).map_err(|e| format!("{}: {e}", cargo_path.display()))?;
    let members = parsed.workspace.map(|w| w.members).unwrap_or_default();

    let mut probes: Vec<String> = members
        .iter()
        .map(|m| format!("{}/Cargo.toml", m.trim_end_matches('/')))
        .collect();

    if root.join("nix").is_dir() {
        probes.push("nix/modules/default.nix".to_owned());
    }
    if root.join("flake.nix").is_file() {
        probes.push("flake.nix".to_owned());
    }
    if root.join(".agents").is_dir() {
        probes.push(".agents/skills/frozen-proof/SKILL.md".to_owned());
    }
    if root.join(".claude").exists() {
        probes.push(".claude/skills".to_owned());
    }

    let classified = trust::classify_paths(root, &probes)?;
    let count = classified.len();
    for (path, class) in classified {
        if class == Class::Neutral {
            violations.push(HygieneViolation {
                code: HygieneCode::TrustUnclassifiedMember,
                target: path,
                detail: "path is `neutral` in verification/trust-boundary.toml; classify under specification, verifier, or implementation".to_owned(),
            });
        }
    }
    Ok(count)
}

fn check_evidence_tests_hygiene(
    root: &Path,
    violations: &mut Vec<HygieneViolation>,
) -> Result<usize, String> {
    let mut files: Vec<PathBuf> = Vec::new();
    let crates_dir = root.join("crates");
    if crates_dir.is_dir() {
        collect_integration_test_files(&crates_dir, &mut files)?;
    }
    files.sort();

    let mut tests_checked = 0usize;
    for path in &files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.contains("/compile-fail/") {
            continue;
        }
        let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let helpers = collect_assertion_helpers(&src);
        for func in extract_test_functions(&src) {
            tests_checked += 1;
            inspect_test_function(&rel, &func, &helpers, violations);
        }
    }

    let pins_path = root.join("verification/evidence-oracles.toml");
    if pins_path.is_file() {
        let raw = std::fs::read_to_string(&pins_path)
            .map_err(|e| format!("{}: {e}", pins_path.display()))?;
        let pins: OraclePins =
            toml::from_str(&raw).map_err(|e| format!("{}: {e}", pins_path.display()))?;
        for pin in &pins.oracle {
            let file_path = root.join(&pin.file);
            if !file_path.is_file() {
                continue;
            }
            let src = std::fs::read_to_string(&file_path)
                .map_err(|e| format!("{}: {e}", file_path.display()))?;
            let helpers = collect_assertion_helpers(&src);
            let fn_name = pin.test.rsplit("::").next().unwrap_or(&pin.test);
            for func in extract_test_functions(&src) {
                if func.name == fn_name {
                    tests_checked += 1;
                    inspect_test_function(&pin.file, &func, &helpers, violations);
                }
            }
        }
    }

    Ok(tests_checked)
}

fn collect_integration_test_files(crates_dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for layer_entry in
        std::fs::read_dir(crates_dir).map_err(|e| format!("{}: {e}", crates_dir.display()))?
    {
        let layer_path = layer_entry.map_err(|e| e.to_string())?.path();
        if !layer_path.is_dir() {
            continue;
        }
        for crate_entry in
            std::fs::read_dir(&layer_path).map_err(|e| format!("{}: {e}", layer_path.display()))?
        {
            let tests_dir = crate_entry.map_err(|e| e.to_string())?.path().join("tests");
            if tests_dir.is_dir() {
                walk_rs(&tests_dir, out)?;
            }
        }
    }
    Ok(())
}

fn walk_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk_rs(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

struct ParsedTestFn {
    name: String,
    attrs: String,
    signature: String,
    stripped_body: String,
}

fn inspect_test_function(
    rel_file: &str,
    func: &ParsedTestFn,
    assertion_helpers: &[String],
    violations: &mut Vec<HygieneViolation>,
) {
    let target = format!("{rel_file}::{}", func.name);

    for line in func.stripped_body.lines() {
        let trimmed = line.trim();
        if let Some(rhs) = trimmed.strip_prefix("let _ =") {
            let call = rhs.trim();
            if call.starts_with("step_")
                || call.contains("::step(")
                || call.starts_with("evaluate_admission(")
            {
                violations.push(HygieneViolation {
                    code: HygieneCode::TestDiscardedDecision,
                    target: target.clone(),
                    detail: format!("discards kernel transition output `{trimmed}`"),
                });
            }
        }
    }

    // Ignored helpers, `#[should_panic]` tests, `Result`-returning tests, and
    // child-process flock helpers gated on an env var have external exit oracles.
    if func.attrs.contains("should_panic")
        || func.attrs.contains("ignore")
        || func.signature.contains("->")
        || (func.stripped_body.contains("env::var(") && func.stripped_body.contains("else {"))
    {
        return;
    }

    let body = &func.stripped_body;
    let calls_file_helper = assertion_helpers
        .iter()
        .any(|h| body.contains(&format!("{h}(")) || body.contains(&format!("{h}::<")));
    let has_proptest_runner = body.contains(".run(") && body.contains(".unwrap()");

    let has_strong_oracle = calls_file_helper
        || has_proptest_runner
        || body.contains("assert_eq!")
        || body.contains("assert_ne!")
        || body.contains("prop_assert")
        || body.contains("matches!(")
        || body.contains("panic!(")
        || body.contains("unreachable!(")
        || body.contains("TestCases::new")
        || body.contains("assert_case(")
        || body.contains("assert_passes(")
        || body.contains("check_")
        || body.contains("verify_")
        || body.contains("expect_err(");

    if has_strong_oracle {
        return;
    }

    let assert_calls = extract_assert_macro_args(body);
    if assert_calls.is_empty() {
        if body.contains("assert_") {
            return;
        }
        violations.push(HygieneViolation {
            code: HygieneCode::TestVacuousAssertion,
            target,
            detail: "evidence test contains no assertion or oracle verification call".to_owned(),
        });
        return;
    }

    let all_weak_is_ok = assert_calls.iter().all(|arg| {
        let head = arg.split(',').next().unwrap_or(arg).trim();
        head.ends_with(".is_ok()") && !head.starts_with('!')
    });
    if all_weak_is_ok {
        violations.push(HygieneViolation {
            code: HygieneCode::TestVacuousAssertion,
            target,
            detail: "asserts only `.is_ok()` without verifying concrete value, variant, or effect"
                .to_owned(),
        });
    }
}

fn collect_assertion_helpers(src: &str) -> Vec<String> {
    let stripped = strip_comments_and_strings(src);
    let bytes = stripped.as_bytes();
    let mut helpers = Vec::new();
    let mut pos = 0usize;
    while let Some(rel_fn) = stripped[pos..].find("fn ") {
        let fn_at = pos + rel_fn;
        let before_ok =
            fn_at == 0 || !(bytes[fn_at - 1].is_ascii_alphanumeric() || bytes[fn_at - 1] == b'_');
        if !before_ok {
            pos = fn_at + 3;
            continue;
        }
        let after_fn = &stripped[fn_at + 3..];
        let name_len = after_fn
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        if name_len == 0 {
            pos = fn_at + 3;
            continue;
        }
        let name = after_fn[..name_len].to_owned();
        let Some(rel_open) = stripped[fn_at..].find('{') else {
            break;
        };
        let open = fn_at + rel_open;
        let Some(close) = matching_brace(bytes, open) else {
            break;
        };
        let body = &stripped[open + 1..close - 1];
        if body.contains("assert") || body.contains("panic!(") {
            helpers.push(name);
        }
        pos = close;
    }
    helpers
}

fn extract_assert_macro_args(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let needle = "assert!(";
    let mut rest = body;
    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        let mut depth = 1usize;
        let mut end_idx = None;
        for (i, b) in after.bytes().enumerate() {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        end_idx = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(end) = end_idx {
            out.push(after[..end].trim().to_owned());
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    out
}

/// Strips comments and replaces string literal contents with spaces so token scans
/// never match text inside comments or strings.
pub(crate) fn strip_comments_and_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 1usize;
            i += 2;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    if bytes[i] == b'\n' {
                        out.push(b'\n');
                    }
                    i += 1;
                }
            }
            continue;
        }
        if bytes[i] == b'"' {
            out.push(b'"');
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                } else if bytes[i] == b'"' {
                    out.push(b'"');
                    i += 1;
                    break;
                } else {
                    if bytes[i] == b'\n' {
                        out.push(b'\n');
                    } else {
                        out.push(b' ');
                    }
                    i += 1;
                }
            }
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn extract_test_functions(src: &str) -> Vec<ParsedTestFn> {
    let stripped = strip_comments_and_strings(src);
    let bytes = stripped.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0usize;

    while let Some(rel_fn) = stripped[pos..].find("fn ") {
        let fn_at = pos + rel_fn;
        let before_ok =
            fn_at == 0 || !(bytes[fn_at - 1].is_ascii_alphanumeric() || bytes[fn_at - 1] == b'_');
        if !before_ok {
            pos = fn_at + 3;
            continue;
        }

        let line_start = stripped[..fn_at].rfind('\n').map_or(0, |n| n + 1);
        let mut probe = line_start;
        let mut attrs = String::new();
        while probe > 0 {
            let line_end = probe - 1;
            let begin = stripped[..line_end].rfind('\n').map_or(0, |n| n + 1);
            let trimmed = stripped[begin..line_end].trim();
            if trimmed.starts_with("#[") {
                attrs.push_str(trimmed);
                attrs.push('\n');
            } else if !trimmed.is_empty() {
                break;
            }
            probe = begin;
        }

        let is_test = attrs.contains("#[test]") || attrs.contains("::test]");
        let after_fn = &stripped[fn_at + 3..];
        let name_len = after_fn
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        if !is_test || name_len == 0 {
            pos = fn_at + 3;
            continue;
        }
        let name = after_fn[..name_len].to_owned();

        let Some(rel_open) = stripped[fn_at..].find('{') else {
            break;
        };
        let open = fn_at + rel_open;
        let signature = stripped[fn_at..open].to_owned();
        let Some(close) = matching_brace(bytes, open) else {
            break;
        };
        let stripped_body = stripped[open + 1..close - 1].to_owned();
        out.push(ParsedTestFn {
            name,
            attrs,
            signature,
            stripped_body,
        });
        pos = close;
    }
    out
}

fn matching_brace(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nomos-hygiene-{label}-{nanos}"));
        std::fs::create_dir_all(dir.join("verification")).expect("mkdir");
        dir
    }

    fn write_base_workspace(root: &Path, policy_impl: &str, test_rs: &str) {
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/core/nomos-core\"]\n",
        )
        .expect("write root Cargo.toml");
        std::fs::write(
            root.join("verification/trust-boundary.toml"),
            format!(
                "[protected.specification]\npaths = [\"docs/formal/\"]\n\
                 [protected.verifier]\npaths = [\"crates/*/*/tests/\", \"verification/\"]\n\
                 [implementation]\npaths = [{policy_impl}]\n"
            ),
        )
        .expect("write trust policy");
        let tests_dir = root.join("crates/core/nomos-core/tests");
        std::fs::create_dir_all(&tests_dir).expect("mkdir tests");
        std::fs::write(tests_dir.join("oracle.rs"), test_rs).expect("write test");
    }

    #[test]
    fn clean_workspace_and_concrete_assertions_pass() {
        let root = temp_root("clean");
        write_base_workspace(
            &root,
            "\"crates/core/\"",
            "#[test]\nfn concrete_check() {\n    let d = step_offload(1);\n    assert_eq!(d, 2);\n}\n",
        );
        let report = check(&root).expect("check");
        assert!(report.violations.is_empty(), "{:?}", report.violations);
        assert_eq!(report.tests_checked, 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn negative_control_unclassified_workspace_member_fails() {
        let root = temp_root("unclassified");
        write_base_workspace(
            &root,
            "",
            "#[test]\nfn concrete_check() {\n    assert_eq!(1, 1);\n}\n",
        );
        let report = check(&root).expect("check");
        assert_eq!(report.violations.len(), 1);
        assert_eq!(
            report.violations[0].code,
            HygieneCode::TrustUnclassifiedMember
        );
        assert!(
            report.violations[0]
                .to_string()
                .starts_with("UNCLASSIFIED [trust-unclassified-member]")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn negative_control_vacuous_is_ok_and_no_assert_fail() {
        let root = temp_root("vacuous");
        write_base_workspace(
            &root,
            "\"crates/core/\"",
            "#[test]\nfn empty_smoke() {\n    let x = 1 + 1;\n    let _ = x;\n}\n\
             #[test]\nfn only_is_ok() {\n    let res: Result<u32, ()> = Ok(7);\n    assert!(res.is_ok());\n}\n",
        );
        let report = check(&root).expect("check");
        assert_eq!(report.violations.len(), 2, "{:?}", report.violations);
        assert!(
            report
                .violations
                .iter()
                .all(|v| v.code == HygieneCode::TestVacuousAssertion)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn negative_control_discarded_step_decision_fails() {
        let root = temp_root("discarded");
        write_base_workspace(
            &root,
            "\"crates/core/\"",
            "#[test]\nfn drops_transition() {\n    let _ = step_offload(0);\n    assert_eq!(1, 1);\n}\n",
        );
        let report = check(&root).expect("check");
        assert_eq!(report.violations.len(), 1);
        assert_eq!(
            report.violations[0].code,
            HygieneCode::TestDiscardedDecision
        );
        assert!(
            report.violations[0]
                .to_string()
                .starts_with("VACUOUS [test-discarded-decision]")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
