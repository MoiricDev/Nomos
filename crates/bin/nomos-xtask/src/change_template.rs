//! Pull-request body and slice-card template verifier (ADR 0022 §4).
//!
//! Validates that a pull-request body or slice card contains every required
//! section, and that its `Complexity` section either declares `exempt: <reason>`
//! or provides a table using named domain size variables without bare `O(n)`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::Serialize;

/// Stable failure codes for change-template verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TemplateCode {
    /// A required section is missing or empty.
    MissingSection,
    /// A complexity bound uses bare `O(n)` instead of named domain variables.
    UnnamedComplexityVariable,
    /// A pull request or slice card cites a percentage coverage or mutation score target (ADR 0015 §8).
    ForbiddenScoreTarget,
}

impl TemplateCode {
    /// The stable kebab-case identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            TemplateCode::MissingSection => "missing-section",
            TemplateCode::UnnamedComplexityVariable => "unnamed-complexity-variable",
            TemplateCode::ForbiddenScoreTarget => "forbidden-score-target",
        }
    }
}

/// One template violation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct TemplateViolation {
    /// Stable failure code.
    pub code: TemplateCode,
    /// Section name or location.
    pub section: String,
    /// Human-readable detail.
    pub detail: String,
}

impl fmt::Display for TemplateViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "TEMPLATE [{}] {}: {}",
            self.code.as_str(),
            self.section,
            self.detail
        )
    }
}

const SLICE_CARD_SECTIONS: &[&str] = &[
    "Goal",
    "Layers",
    "Reuses",
    "Owns",
    "Oracle",
    "Complexity",
    "ADRs and Trust-Boundary Commits",
    "Deletes",
    "Depends On",
    "Unchecked",
];

const PR_BODY_SECTIONS: &[&str] = &[
    "What and Why",
    "Slice",
    "Layers",
    "Capabilities",
    "Oracle",
    "Anti-Gaming and Frozen Proof",
    "Complexity",
    "Trust Boundary",
    "Deletions",
    "Commands Run",
    "Unchecked Behavior",
];

/// Validates a PR body or slice card at `path`.
pub fn check_file(path: &Path) -> Result<Vec<TemplateViolation>, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(check_markdown(&raw))
}

/// Validates the Markdown contents of a PR body or slice card.
pub fn check_markdown(markdown: &str) -> Vec<TemplateViolation> {
    let sections = parse_sections(markdown);
    let is_pr_body = sections.contains_key("What and Why") || sections.contains_key("Commands Run");
    let required = if is_pr_body {
        PR_BODY_SECTIONS
    } else {
        SLICE_CARD_SECTIONS
    };

    let mut violations = Vec::new();
    for &name in required {
        match sections.get(name) {
            None => violations.push(TemplateViolation {
                code: TemplateCode::MissingSection,
                section: name.to_owned(),
                detail: "required section heading is missing".to_owned(),
            }),
            Some(body) if strip_html_comments(body).trim().is_empty() => {
                violations.push(TemplateViolation {
                    code: TemplateCode::MissingSection,
                    section: name.to_owned(),
                    detail: "required section has no content".to_owned(),
                });
            }
            Some(_) => {}
        }
    }

    if let Some(complexity_body) = sections.get("Complexity") {
        let cleaned = strip_html_comments(complexity_body);
        if !cleaned.trim().is_empty() {
            check_complexity_section(&cleaned, &mut violations);
        }
    }

    if let Some(anti_gaming_body) = sections.get("Anti-Gaming and Frozen Proof") {
        let cleaned = strip_html_comments(anti_gaming_body);
        if !cleaned.trim().is_empty() {
            check_anti_gaming_section(&cleaned, &mut violations);
        }
    }

    violations
}

fn check_anti_gaming_section(body: &str, violations: &mut Vec<TemplateViolation>) {
    if let Some(exempt_reason) = find_exempt_reason(body) {
        if exempt_reason.is_empty() {
            violations.push(TemplateViolation {
                code: TemplateCode::MissingSection,
                section: "Anti-Gaming and Frozen Proof".to_owned(),
                detail: "'exempt:' requires a non-empty reason".to_owned(),
            });
        }
        return;
    }

    for line in body.lines() {
        let lower = line.to_ascii_lowercase();
        if (lower.contains("mutation score") || lower.contains("coverage"))
            && lower.bytes().any(|b| b == b'%')
        {
            violations.push(TemplateViolation {
                code: TemplateCode::ForbiddenScoreTarget,
                section: "Anti-Gaming and Frozen Proof".to_owned(),
                detail: format!(
                    "percentage coverage or mutation score claim is forbidden (ADR 0015 §8): '{}'",
                    line.trim()
                ),
            });
        }
    }
}

fn check_complexity_section(body: &str, violations: &mut Vec<TemplateViolation>) {
    if let Some(exempt_reason) = find_exempt_reason(body) {
        if exempt_reason.is_empty() {
            violations.push(TemplateViolation {
                code: TemplateCode::MissingSection,
                section: "Complexity".to_owned(),
                detail: "'exempt:' requires a non-empty reason".to_owned(),
            });
        }
        return;
    }

    let table_lines: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('|'))
        .collect();
    if table_lines.len() < 3 {
        violations.push(TemplateViolation {
            code: TemplateCode::MissingSection,
            section: "Complexity".to_owned(),
            detail: "expected a Markdown table or 'exempt: <reason>'".to_owned(),
        });
        return;
    }

    for (idx, row) in table_lines.iter().enumerate() {
        // Skip header row (0) and separator row (1).
        if idx < 2 {
            continue;
        }
        if contains_bare_big_o_n(row) {
            violations.push(TemplateViolation {
                code: TemplateCode::UnnamedComplexityVariable,
                section: "Complexity".to_owned(),
                detail: format!("bare O(n) in row '{row}'; use named domain variables"),
            });
        }
    }
}

fn find_exempt_reason(body: &str) -> Option<&str> {
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("exempt:")
            .or_else(|| trimmed.strip_prefix("Exempt:"))
        {
            return Some(rest.trim());
        }
    }
    None
}

fn contains_bare_big_o_n(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'O' && bytes[i + 1] == b'(' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'n' {
                let next = bytes.get(j + 1).copied();
                let is_word_boundary = match next {
                    None => true,
                    Some(b) => !b.is_ascii_alphanumeric() && b != b'_',
                };
                if is_word_boundary {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

fn parse_sections(markdown: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut current_name: Option<String> = None;
    let mut current_body = String::new();

    for line in markdown.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            if let Some(prev) = current_name.take() {
                map.insert(prev, std::mem::take(&mut current_body));
            }
            current_name = Some(heading.trim().to_owned());
        } else if current_name.is_some() {
            current_body.push_str(line);
            current_body.push('\n');
        }
    }
    if let Some(prev) = current_name {
        map.insert(prev, current_body);
    }
    map
}

fn strip_html_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 4..].find("-->") {
            rest = &rest[start + 4 + end + 3..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_slice_card_with_named_variables_passes() {
        let md = r#"# Slice 01: Example

## Goal
Deliver capability.

## Layers
| Layer | Module | Change |
| --- | --- | --- |
| Core | `nomos-core` | Add module |

## Reuses
None.

## Owns
`clock-stamp`

## Oracle
Unit tests.

## Complexity
| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `stamp` | $O(|C|)$ | $O(1)$ | yes | scaling record |

## ADRs and Trust-Boundary Commits
ADR 0022.

## Deletes
None.

## Depends On
Slice 00.

## Unchecked
None.
"#;
        let violations = check_markdown(md);
        assert!(violations.is_empty(), "{violations:?}");
    }

    #[test]
    fn valid_pr_body_with_exempt_passes() {
        let md = r#"
## What and Why
Docs update.

## Slice
none: docs

## Layers
| Layer | Change |
| --- | --- |
| Core | untouched |

## Capabilities
- Reuses: none

## Oracle
lint_prose.py

## Anti-Gaming and Frozen Proof
exempt: documentation only

## Complexity
exempt: documentation only

## Trust Boundary
none

## Deletions
0 lines

## Commands Run
- [x] `cargo fmt --all --check`

## Unchecked Behavior
None.
"#;
        let violations = check_markdown(md);
        assert!(violations.is_empty(), "{violations:?}");
    }

    #[test]
    fn negative_control_missing_section() {
        let md = r#"
## Goal
Only goal is present.
"#;
        let violations = check_markdown(md);
        assert!(
            violations
                .iter()
                .any(|v| v.code == TemplateCode::MissingSection && v.section == "Oracle")
        );
        assert!(
            violations[0]
                .to_string()
                .starts_with("TEMPLATE [missing-section]")
        );
    }

    #[test]
    fn negative_control_bare_big_o_n() {
        let md = r#"
## Goal
Do work.
## Layers
Bin only.
## Reuses
None.
## Owns
None.
## Oracle
Test.
## Complexity
| Function | Time | Aux space | Hot path | Evidence owed |
| --- | --- | --- | --- | --- |
| `scan` | O(n log n) | O(1) | no | proof |
## ADRs and Trust-Boundary Commits
None.
## Deletes
None.
## Depends On
None.
## Unchecked
None.
"#;
        let violations = check_markdown(md);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].code, TemplateCode::UnnamedComplexityVariable);
        assert!(
            violations[0]
                .to_string()
                .starts_with("TEMPLATE [unnamed-complexity-variable]")
        );
    }

    #[test]
    fn negative_control_forbidden_percentage_score_claim() {
        let md = r#"
## What and Why
Add feature.
## Slice
docs/plans/slices/24-example.md
## Layers
| Layer | Change |
| --- | --- |
| Core | touched |
## Capabilities
- Reuses: clock-stamp
## Oracle
SM-CLOCK-001
## Anti-Gaming and Frozen Proof
Achieved mutation score: 96% and line coverage: 98%.
## Complexity
exempt: docs
## Trust Boundary
none
## Deletions
0 lines
## Commands Run
- [x] `cargo test --workspace --locked`
## Unchecked Behavior
None.
"#;
        let violations = check_markdown(md);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert_eq!(violations[0].code, TemplateCode::ForbiddenScoreTarget);
        assert!(
            violations[0]
                .to_string()
                .starts_with("TEMPLATE [forbidden-score-target]")
        );
    }
}
