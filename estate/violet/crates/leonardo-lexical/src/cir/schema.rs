//! Recursion-free CIR JSON Schema and strict/free proposal parser.

use serde_json::{Value, json};

use super::CirProposal;

/// Strict, recursion-free JSON Schema for `CirProposal` used identically across:
/// - `llguidance 1.9.1` (Rust parity & validation)
/// - `mistral.rs 0.9.5` (`response_format: json_schema` via `llguidance 1.4.0`)
/// - `llama.cpp b12110` (`json_schema` -> GBNF)
pub fn cir_json_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "status": {
                "type": "string",
                "enum": ["ground", "abstain_contradiction", "abstain_ambiguous"]
            },
            "precondition": {
                "type": "array",
                "maxItems": 4,
                "items": {
                    "type": "object",
                    "properties": {
                        "var": {
                            "type": "string",
                            "enum": [
                                "role_level",
                                "risk_score",
                                "load_pct",
                                "quota_used",
                                "mfa",
                                "verified",
                                "emergency",
                                "sandboxed"
                            ]
                        },
                        "op": {
                            "type": "string",
                            "enum": ["<", "<=", ">", ">=", "==", "!="]
                        },
                        "val": {
                            "type": "integer",
                            "minimum": 0,
                            "maximum": 100
                        }
                    },
                    "required": ["var", "op", "val"],
                    "additionalProperties": false
                }
            },
            "rule_dnf": {
                "type": "array",
                "maxItems": 4,
                "items": {
                    "type": "array",
                    "maxItems": 4,
                    "items": {
                        "type": "object",
                        "properties": {
                            "var": {
                                "type": "string",
                                "enum": [
                                    "role_level",
                                    "risk_score",
                                    "load_pct",
                                    "quota_used",
                                    "mfa",
                                    "verified",
                                    "emergency",
                                    "sandboxed"
                                ]
                            },
                            "op": {
                                "type": "string",
                                "enum": ["<", "<=", ">", ">=", "==", "!="]
                            },
                            "val": {
                                "type": "integer",
                                "minimum": 0,
                                "maximum": 100
                            }
                        },
                        "required": ["var", "op", "val"],
                        "additionalProperties": false
                    }
                }
            }
        },
        "required": ["status", "precondition", "rule_dnf"],
        "additionalProperties": false
    })
}

/// Extract and parse a `CirProposal` from raw model output.
///
/// - When `allow_markdown_extract` is `false` (constrained mode), the entire trimmed output must be valid JSON.
/// - When `allow_markdown_extract` is `true` (free decoding), we first try exact JSON, then strip a single
///   fenced JSON block or first balanced `{...}` object so free decoding is judged fairly on JSON structure
///   without silently fabricating missing fields.
pub fn parse_cir_proposal(raw: &str, allow_markdown_extract: bool) -> Result<CirProposal, String> {
    let trimmed = raw.trim();
    if let Ok(p) = serde_json::from_str::<CirProposal>(trimmed) {
        p.validate()?;
        return Ok(p);
    }
    if !allow_markdown_extract {
        return Err("raw output is not strict CirProposal JSON".into());
    }
    // Strip <think>...</think> blocks if emitted by reasoning models in free mode.
    let without_think = if let Some(end_idx) = trimmed.rfind("</think>") {
        trimmed[end_idx + "</think>".len()..].trim()
    } else {
        trimmed
    };
    if let Ok(p) = serde_json::from_str::<CirProposal>(without_think) {
        p.validate()?;
        return Ok(p);
    }
    // Extract first balanced JSON object `{ ... }`.
    if let Some(obj_str) = extract_first_json_object(without_think) {
        let p: CirProposal =
            serde_json::from_str(obj_str).map_err(|e| format!("invalid CirProposal JSON: {e}"))?;
        p.validate()?;
        return Ok(p);
    }
    Err("no valid CirProposal JSON object found in free output".into())
}

fn extract_first_json_object(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    let start = s.find('{')?;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, &b) in bytes[start..].iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&s[start..=start + i]);
                }
            }
            _ => {}
        }
    }
    None
}

