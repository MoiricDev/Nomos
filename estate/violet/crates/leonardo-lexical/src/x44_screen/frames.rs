//! Panel A (`thermal_interlock_v1`) & Panel B (`clinical_dosing_v1`) `SpecFrameDescriptor`s,
//! bijective renamings to `legacy_access_v1`, dynamic CIR JSON schemas, and inverse parsing.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::cir::{
    BijectiveRename, CirProposal, DescriptorAtom, DescriptorProposal, DomainVarKind,
    DomainVarSpec, ProposalStatus, SpecFrameDescriptor,
};

use super::X44Panel;

const PANEL_A_PAIRS: [(&str, &str); 8] = [
    ("role_level", "valve_tier"),
    ("risk_score", "temp_c"),
    ("load_pct", "pressure_pct"),
    ("quota_used", "coolant_used"),
    ("mfa", "interlock_ok"),
    ("verified", "sensor_valid"),
    ("emergency", "manual_bypass"),
    ("sandboxed", "scram_active"),
];

const PANEL_B_PAIRS: [(&str, &str); 8] = [
    ("role_level", "acuity_tier"),
    ("risk_score", "toxicity_idx"),
    ("load_pct", "renal_load"),
    ("quota_used", "dose_used"),
    ("mfa", "dual_signoff"),
    ("verified", "lab_verified"),
    ("emergency", "attending_override"),
    ("sandboxed", "code_blue"),
];

pub fn panel_pairs(panel: X44Panel) -> &'static [(&'static str, &'static str); 8] {
    match panel {
        X44Panel::PanelA => &PANEL_A_PAIRS,
        X44Panel::PanelB => &PANEL_B_PAIRS,
    }
}

/// Exact domain-native `SpecFrameDescriptor` for Panel A (`valve_tier` [0..3]) or Panel B (`acuity_tier` [0..3]).
pub fn panel_strict_descriptor(panel: X44Panel) -> SpecFrameDescriptor {
    let pairs = panel_pairs(panel);
    let variables = vec![
        DomainVarSpec::bounded_int(pairs[0].1, 0, 3),
        DomainVarSpec::bounded_int(pairs[1].1, 0, 100),
        DomainVarSpec::bounded_int(pairs[2].1, 0, 100),
        DomainVarSpec::bounded_int(pairs[3].1, 0, 100),
        DomainVarSpec::bool_var(pairs[4].1),
        DomainVarSpec::bool_var(pairs[5].1),
        DomainVarSpec::bool_var(pairs[6].1),
        DomainVarSpec::bool_var(pairs[7].1),
    ];
    SpecFrameDescriptor {
        frame_id: panel.frame_id().into(),
        epoch: 1,
        authority_tag: match panel {
            X44Panel::PanelA => "leonardo.thermal.v1".into(),
            X44Panel::PanelB => "leonardo.clinical.v1".into(),
        },
        variables,
    }
}

/// Verified bijective rename from `SpecFrameDescriptor::legacy_access_v1()` -> panel frame.
pub fn legacy_to_panel_bijection(panel: X44Panel) -> BijectiveRename {
    let legacy = SpecFrameDescriptor::legacy_access_v1();
    let map: BTreeMap<String, String> = panel_pairs(panel)
        .iter()
        .map(|(old, new)| ((*old).to_string(), (*new).to_string()))
        .collect();
    legacy
        .rename_bijectively(panel.frame_id(), &map)
        .expect("static panel bijection is valid")
}

/// Verified bijective rename from domain-native panel descriptor -> legacy variable names.
pub fn panel_to_legacy_bijection(panel: X44Panel) -> BijectiveRename {
    let strict = panel_strict_descriptor(panel);
    let map: BTreeMap<String, String> = panel_pairs(panel)
        .iter()
        .map(|(legacy_name, panel_name)| ((*panel_name).to_string(), (*legacy_name).to_string()))
        .collect();
    strict
        .rename_bijectively("legacy_access_v1", &map)
        .expect("static inverse panel bijection is valid")
}

/// Strict recursion-free CIR JSON Schema parameterized by `SpecFrameDescriptor` variable names.
pub fn cir_json_schema_for_descriptor(desc: &SpecFrameDescriptor) -> Value {
    let var_names: Vec<Value> = desc.variables.iter().map(|v| json!(v.name)).collect();
    let atom_schema = json!({
        "type": "object",
        "properties": {
            "var": {
                "type": "string",
                "enum": var_names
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
    });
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
                "items": atom_schema.clone()
            },
            "rule_dnf": {
                "type": "array",
                "maxItems": 4,
                "items": {
                    "type": "array",
                    "maxItems": 4,
                    "items": atom_schema
                }
            }
        },
        "required": ["status", "precondition", "rule_dnf"],
        "additionalProperties": false
    })
}

/// Dynamic system prompt matching `benchmark::system_prompt()` for an arbitrary `SpecFrameDescriptor`.
pub fn system_prompt_for_descriptor(desc: &SpecFrameDescriptor) -> String {
    let int_vars: Vec<String> = desc
        .variables
        .iter()
        .filter_map(|v| match v.kind {
            DomainVarKind::BoundedInt { min, max } => Some(format!("{} ({min}..{max})", v.name)),
            DomainVarKind::Bool => None,
        })
        .collect();
    let bool_vars: Vec<&str> = desc
        .variables
        .iter()
        .filter(|v| v.is_bool())
        .map(|v| v.name.as_str())
        .collect();
    let example_int = desc
        .variables
        .iter()
        .find(|v| !v.is_bool())
        .map_or("temp_c", |v| v.name.as_str());
    format!(
        "You are a formal specification translator. Output ONLY a single compact JSON object matching this exact schema:\n\
{{\"status\":\"ground\"|\"abstain_contradiction\"|\"abstain_ambiguous\",\"precondition\":[Atom,...],\"rule_dnf\":[[Atom,...],...]}}\n\
Each Atom MUST be {{\"var\":\"<name>\",\"op\":\"<op>\",\"val\":<int>}}.\n\
Variables (frame {}):\n\
- Integer: {}\n\
- Boolean (op \"==\" with val 1 for true/enabled/active, val 0 for false/disabled/off): {}\n\
Operators: \"<\", \"<=\", \">\", \">=\", \"==\", \"!=\".\n\
Semantics: (AND of precondition atoms) => (OR of rule_dnf AND-clauses).\n\
Rules:\n\
1. For unconditional rules (Allow/Permit/Grant/Approve/Reject/Deny/Block without a separate guard), set \"precondition\":[] and put the allowed condition ONLY in \"rule_dnf\". NEVER duplicate rule_dnf into precondition.\n\
2. For conditional rules (\"For X, require Y\" / \"Whenever X, enforce Y\" / \"If X, then Y\"), put guard X in \"precondition\" and obligation Y in \"rule_dnf\".\n\
3. Translate rejection/prohibition rules into the condition under which a request IS ALLOWED (e.g. \"Reject if {example_int} >= 50\" -> precondition:[], rule_dnf:[[{{\"var\":\"{example_int}\",\"op\":\"<\",\"val\":50}}]]).\n\
4. Use \"status\":\"abstain_contradiction\" with empty arrays if the rule states an impossible premise or self-contradiction.\n\
5. Use \"status\":\"abstain_ambiguous\" with empty arrays if the rule has vague thresholds without numbers, unparenthesized \"A or B and C\" / \"A and B or C\" precedence ambiguity, or references an undeclared observable outside the frame.\n\
Output compact single-line JSON only. No markdown fences, no commentary.",
        desc.frame_id,
        int_vars.join(", "),
        bool_vars.join(", "),
    )
}

/// Public deterministic symbol-binding table derived from `SpecFrameDescriptor::rename_bijectively`.
pub fn symbol_binding_table(panel: X44Panel) -> String {
    let ren = legacy_to_panel_bijection(panel);
    let entries: Vec<String> = ren
        .inverse
        .iter()
        .map(|(panel_var, legacy_var)| format!("{panel_var} -> {legacy_var}"))
        .collect();
    format!(
        "Public Symbol Binding Table ({} -> legacy_access_v1, frame_digest={}): {}",
        panel.frame_id(),
        ren.target_descriptor.digest_hex(),
        entries.join(", ")
    )
}

/// Deterministically rewrite canonical legacy variable identifiers into panel-native identifiers
/// using word-boundary replacement backed by `SpecFrameDescriptor::rename_bijectively`.
pub fn rewrite_prose_to_panel(canonical_prose: &str, panel: X44Panel) -> String {
    let ren = legacy_to_panel_bijection(panel);
    let mut out = String::with_capacity(canonical_prose.len() + 32);
    let mut tok = String::new();
    for ch in canonical_prose.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            tok.push(ch);
        } else {
            if !tok.is_empty() {
                if let Some(mapped) = ren.forward.get(&tok) {
                    out.push_str(mapped);
                } else {
                    out.push_str(&tok);
                }
                tok.clear();
            }
            out.push(ch);
        }
    }
    if !tok.is_empty() {
        if let Some(mapped) = ren.forward.get(&tok) {
            out.push_str(mapped);
        } else {
            out.push_str(&tok);
        }
    }
    out
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAlphaProposal {
    status: ProposalStatus,
    precondition: Vec<DescriptorAtom>,
    rule_dnf: Vec<Vec<DescriptorAtom>>,
}

/// Parse an `alpha_direct` candidate JSON string using panel-native variable names, validate
/// against `panel_strict_descriptor(panel)`, and bijectively inverse-map to canonical `CirProposal`.
pub fn parse_alpha_direct_to_legacy(
    raw: &str,
    panel: X44Panel,
    allow_extract: bool,
) -> Result<CirProposal, String> {
    let trimmed = raw.trim();
    let parsed: RawAlphaProposal = match serde_json::from_str(trimmed) {
        Ok(p) => p,
        Err(_) if allow_extract => {
            let body = trimmed
                .rfind("</think>")
                .map_or(trimmed, |i| trimmed[i + "</think>".len()..].trim());
            let obj = extract_balanced_json(body)
                .ok_or_else(|| "no valid alpha_direct JSON object found".to_string())?;
            serde_json::from_str(obj).map_err(|e| format!("invalid alpha_direct JSON: {e}"))?
        }
        Err(e) => return Err(format!("raw alpha_direct output is not strict JSON: {e}")),
    };

    let desc = panel_strict_descriptor(panel);
    let inv = panel_to_legacy_bijection(panel);

    if parsed.precondition.len() > 8 {
        return Err("alpha_direct precondition exceeds max 8 atoms".into());
    }
    if parsed.rule_dnf.len() > 8 {
        return Err("alpha_direct rule_dnf exceeds max 8 clauses".into());
    }

    let mut mapped_pre = Vec::with_capacity(parsed.precondition.len());
    for atom in &parsed.precondition {
        atom.validate(&desc)?;
        mapped_pre.push(atom.rename(&inv)?);
    }

    let mut mapped_dnf = Vec::with_capacity(parsed.rule_dnf.len());
    for clause in &parsed.rule_dnf {
        if clause.len() > 8 {
            return Err("alpha_direct rule_dnf clause exceeds max 8 atoms".into());
        }
        let mut mc = Vec::with_capacity(clause.len());
        for atom in clause {
            atom.validate(&desc)?;
            mc.push(atom.rename(&inv)?);
        }
        mapped_dnf.push(mc);
    }

    let dp = DescriptorProposal {
        status: parsed.status,
        frame_digest: SpecFrameDescriptor::legacy_access_v1().digest_hex(),
        precondition: mapped_pre,
        rule_dnf: mapped_dnf,
    };
    dp.to_legacy()
}

fn extract_balanced_json(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for (i, b) in s.as_bytes()[start..].iter().copied().enumerate() {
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
