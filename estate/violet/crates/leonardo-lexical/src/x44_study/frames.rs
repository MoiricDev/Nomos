//! Study X-44 4-domain `SpecFrameDescriptor` registry, clean single-schema system prompts
//! (`direct_dnf` and `surface_ir`), JSON schemas, and domain-native `Direct-DNF` parser.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cir::{
    DescriptorAtom, DescriptorProposal, DomainVarKind, DomainVarSpec, ProposalStatus,
    SpecFrameDescriptor,
};
use crate::surface_ir::surface_ir_json_schema_for_descriptor;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyDomain {
    AccessControl,
    ThermalInterlock,
    ClinicalDosing,
    GridDispatch,
}

impl StudyDomain {
    pub const ALL: [StudyDomain; 4] = [
        Self::AccessControl, Self::ThermalInterlock, Self::ClinicalDosing, Self::GridDispatch,
    ];

    pub fn frame_id(self) -> &'static str {
        match self {
            Self::AccessControl => "access_control_v1",
            Self::ThermalInterlock => "thermal_interlock_v1",
            Self::ClinicalDosing => "clinical_dosing_v1",
            Self::GridDispatch => "grid_dispatch_v1",
        }
    }

    pub fn from_frame_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.frame_id() == s)
    }

    pub fn authority_tag(self) -> &'static str {
        match self {
            Self::AccessControl => "leonardo.access.v1",
            Self::ThermalInterlock => "leonardo.thermal.v1",
            Self::ClinicalDosing => "leonardo.clinical.v1",
            Self::GridDispatch => "leonardo.grid.v1",
        }
    }

    pub fn action_noun(self) -> &'static str {
        match self {
            Self::AccessControl => "access request",
            Self::ThermalInterlock => "interlock release",
            Self::ClinicalDosing => "dosing order",
            Self::GridDispatch => "feeder dispatch",
        }
    }

    pub fn int_vars(self) -> [&'static str; 4] {
        match self {
            Self::AccessControl => ["role_level", "risk_score", "load_pct", "quota_used"],
            Self::ThermalInterlock => ["core_temp", "chamber_psi", "coolant_pct", "thermal_load"],
            Self::ClinicalDosing => ["dose_mg", "patient_kg", "renal_score", "age_yrs"],
            Self::GridDispatch => ["voltage_kv", "feeder_pct", "reserve_pct", "freq_dev"],
        }
    }

    pub fn bool_vars(self) -> [&'static str; 4] {
        match self {
            Self::AccessControl => ["mfa", "verified", "emergency", "sandboxed"],
            Self::ThermalInterlock => ["trip_armed", "bypass_open", "probe_ok", "manual_lock"],
            Self::ClinicalDosing => ["allergy_flag", "pregnant", "attending_ok", "stat_order"],
            Self::GridDispatch => ["breaker_ok", "island_mode", "dispatch_ok", "shed_active"],
        }
    }

    /// Zero-stem synonyms aligned with `leonardo_verify::bitemporal::hybrid_proj` concept clusters.
    pub fn zero_stem_synonyms(self) -> ([&'static str; 4], [&'static str; 4]) {
        match self {
            Self::AccessControl => (
                ["clearance", "threat", "utilization", "allowance"],
                ["2fa", "vetted", "breakglass", "isolated"],
            ),
            Self::ThermalInterlock => (
                ["pyrometer", "pressure", "chiller", "wattage"],
                ["scram", "vent", "telemetry", "lockout"],
            ),
            Self::ClinicalDosing => (
                ["bolus", "weight", "creatinine", "pediatric"],
                ["anaphylaxis", "gestation", "cosign", "code_blue"],
            ),
            Self::GridDispatch => (
                ["kilovolt", "demand", "soc", "hertz"],
                ["recloser", "microgrid", "scada", "outage"],
            ),
        }
    }

    pub fn descriptor(self) -> SpecFrameDescriptor {
        let (iv, bv) = (self.int_vars(), self.bool_vars());
        let v0_max = if self == Self::AccessControl { 5 } else { 100 };
        SpecFrameDescriptor {
            frame_id: self.frame_id().into(),
            epoch: 1,
            authority_tag: self.authority_tag().into(),
            variables: vec![
                DomainVarSpec::bounded_int(iv[0], 0, v0_max),
                DomainVarSpec::bounded_int(iv[1], 0, 100),
                DomainVarSpec::bounded_int(iv[2], 0, 100),
                DomainVarSpec::bounded_int(iv[3], 0, 100),
                DomainVarSpec::bool_var(bv[0]),
                DomainVarSpec::bool_var(bv[1]),
                DomainVarSpec::bool_var(bv[2]),
                DomainVarSpec::bool_var(bv[3]),
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyRepresentation {
    DirectDnf,
    SurfaceIr,
}

impl StudyRepresentation {
    pub const ALL: [StudyRepresentation; 2] = [Self::DirectDnf, Self::SurfaceIr];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectDnf => "direct_dnf",
            Self::SurfaceIr => "surface_ir",
        }
    }
}

pub fn direct_dnf_json_schema_for_descriptor(desc: &SpecFrameDescriptor) -> Value {
    let var_names: Vec<Value> = desc.variables.iter().map(|v| json!(v.name)).collect();
    let (min_v, max_v) = desc.variables.iter().fold((i64::MAX, i64::MIN), |(lo, hi), v| {
        let (a, b) = v.bounds();
        (lo.min(a), hi.max(b))
    });
    let atom = json!({
        "type": "object",
        "properties": {
            "var": { "type": "string", "enum": var_names },
            "op": { "type": "string", "enum": ["<", "<=", ">", ">=", "==", "!="] },
            "val": { "type": "integer", "minimum": min_v, "maximum": max_v }
        },
        "required": ["var", "op", "val"],
        "additionalProperties": false
    });
    json!({
        "type": "object",
        "properties": {
            "status": { "type": "string", "enum": ["ground", "abstain_contradiction", "abstain_ambiguous"] },
            "precondition": { "type": "array", "maxItems": 4, "items": atom.clone() },
            "rule_dnf": {
                "type": "array", "maxItems": 4,
                "items": { "type": "array", "maxItems": 4, "items": atom }
            }
        },
        "required": ["status", "precondition", "rule_dnf"],
        "additionalProperties": false
    })
}

pub fn json_schema_for_domain(domain: StudyDomain, repr: StudyRepresentation) -> Value {
    let desc = domain.descriptor();
    match repr {
        StudyRepresentation::DirectDnf => direct_dnf_json_schema_for_descriptor(&desc),
        StudyRepresentation::SurfaceIr => surface_ir_json_schema_for_descriptor(&desc),
    }
}

/// Clean single-schema system prompt for one domain and representation (zero binding tables).
pub fn system_prompt_for_domain(domain: StudyDomain, repr: StudyRepresentation) -> String {
    let desc = domain.descriptor();
    let ints: Vec<String> = desc.variables.iter().filter_map(|v| match v.kind {
        DomainVarKind::BoundedInt { min, max } => Some(format!("{} ({min}..{max})", v.name)),
        DomainVarKind::Bool => None,
    }).collect();
    let bools: Vec<&str> = desc.variables.iter().filter(|v| v.is_bool()).map(|v| v.name.as_str()).collect();
    let ex_int = domain.int_vars()[1];
    match repr {
        StudyRepresentation::DirectDnf => format!(
            "You are a formal specification translator. Output ONLY a single compact JSON object matching this exact schema:\n\
{{\"status\":\"ground\"|\"abstain_contradiction\"|\"abstain_ambiguous\",\"precondition\":[Atom,...],\"rule_dnf\":[[Atom,...],...]}}\n\
Each Atom MUST be {{\"var\":\"<name>\",\"op\":\"<op>\",\"val\":<int>}}.\n\
Variables (frame {}):\n- Integer: {}\n- Boolean (op \"==\" with val 1 for true/enabled/active, val 0 for false/disabled/off): {}\n\
Operators: \"<\", \"<=\", \">\", \">=\", \"==\", \"!=\".\n\
Semantics: (AND of precondition atoms) => (OR of rule_dnf AND-clauses).\n\
Rules:\n1. Unconditional rules: set \"precondition\":[] and put allowed condition ONLY in \"rule_dnf\".\n\
2. Conditional rules: put guard in \"precondition\" and obligation in \"rule_dnf\".\n\
3. Prohibitions: translate to allowed condition (e.g. \"Reject if {ex_int} >= 50\" -> rule_dnf:[[{{\"var\":\"{ex_int}\",\"op\":\"<\",\"val\":50}}]]).\n\
4. Use \"abstain_contradiction\" on impossible rules; \"abstain_ambiguous\" on vague, unparenthesized, or undeclared rules.\n\
Output compact single-line JSON only. No markdown fences, no commentary.",
            desc.frame_id, ints.join(", "), bools.join(", "),
        ),
        StudyRepresentation::SurfaceIr => format!(
            "You are a formal specification translator. Output ONLY a single compact JSON object matching this exact SurfaceIR schema:\n\
{{\"status\":\"ground\"|\"abstain_contradiction\"|\"abstain_ambiguous\",\"guard\":[Atom,...],\"op\":\"and\"|\"or\"|\"not\"|\"xor\"|\"implies\"|\"unless_weak\"|\"unless_strict\",\"branches\":[{{\"neg\":bool,\"join\":\"and\"|\"or\",\"atoms\":[Atom,...]}},...]}}\n\
Each Atom MUST be {{\"var\":\"<name>\",\"op\":\"<op>\",\"val\":<int>,\"rev\":bool}} (rev:false is var <op> val; rev:true is val <op> var).\n\
Variables (frame {}):\n- Integer: {}\n- Boolean (op \"==\" with val 1 for true/enabled/active, val 0 for false/disabled/off): {}\n\
Operators: \"<\", \"<=\", \">\", \">=\", \"==\", \"!=\".\n\
Semantics: (AND guard) => op(branches). 2-branch ops: \"xor\", \"implies\" (b0=>b1), \"unless_weak\" (b0||b1), \"unless_strict\" (b0 XOR b1). \"not\" negates a branch or OR of branches.\n\
Rules:\n1. Set \"guard\":[] for unconditional rules; preserve source structure without manual DNF expansion.\n\
2. Use \"abstain_contradiction\" on contradictions; \"abstain_ambiguous\" on vague, unparenthesized, or undeclared rules.\n\
Output compact single-line JSON only. No markdown fences, no commentary.",
            desc.frame_id, ints.join(", "), bools.join(", "),
        ),
    }
}

pub fn shared_training_system_prompt(repr: StudyRepresentation) -> String {
    match repr {
        StudyRepresentation::DirectDnf => "You are a formal specification translator. Output ONLY a single compact JSON object:\n\
{\"status\":\"ground\"|\"abstain_contradiction\"|\"abstain_ambiguous\",\"precondition\":[Atom,...],\"rule_dnf\":[[Atom,...],...]}\n\
Each Atom is {\"var\":\"<name>\",\"op\":\"<op>\",\"val\":<int>} using ONLY declared Frame variables. Booleans use op \"==\" val 1/0.\n\
Semantics: (AND precondition) => (OR of rule_dnf AND-clauses). Abstain on contradictions or vague/ambiguous/undeclared rules.\n\
Output compact single-line JSON only."
            .into(),
        StudyRepresentation::SurfaceIr => "You are a formal specification translator. Output ONLY a single compact JSON object:\n\
{\"status\":\"ground\"|\"abstain_contradiction\"|\"abstain_ambiguous\",\"guard\":[Atom,...],\"op\":\"and\"|\"or\"|\"not\"|\"xor\"|\"implies\"|\"unless_weak\"|\"unless_strict\",\"branches\":[{\"neg\":bool,\"join\":\"and\"|\"or\",\"atoms\":[Atom,...]},...]}\n\
Each Atom is {\"var\":\"<name>\",\"op\":\"<op>\",\"val\":<int>,\"rev\":bool} using ONLY declared Frame variables. Booleans use op \"==\" val 1/0.\n\
Semantics: (AND guard) => op(branches). Abstain on contradictions or vague/ambiguous/undeclared rules.\n\
Output compact single-line JSON only."
            .into(),
    }
}

pub fn format_rule_user_prompt(domain: StudyDomain, context: &str, rule_prose: &str, repr: StudyRepresentation) -> String {
    let (iv, bv) = (domain.int_vars(), domain.bool_vars());
    let v0_max = if domain == StudyDomain::AccessControl { 5 } else { 100 };
    let target = match repr {
        StudyRepresentation::DirectDnf => "CirProposal",
        StudyRepresentation::SurfaceIr => "SurfaceWireProposal",
    };
    format!(
        "Frame: {} (int: {}[0..{v0_max}], {}[0..100], {}[0..100], {}[0..100]; bool: {}, {}, {}, {})\nDomain: {context}\nRule: {rule_prose}\nRespond with the exact {target} JSON:",
        domain.frame_id(), iv[0], iv[1], iv[2], iv[3], bv[0], bv[1], bv[2], bv[3],
    )
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDirectDnf {
    status: ProposalStatus,
    precondition: Vec<DescriptorAtom>,
    rule_dnf: Vec<Vec<DescriptorAtom>>,
}

pub fn serialize_direct_dnf_wire(dp: &DescriptorProposal) -> Result<String, String> {
    let wire = RawDirectDnf { status: dp.status, precondition: dp.precondition.clone(), rule_dnf: dp.rule_dnf.clone() };
    serde_json::to_string(&wire).map_err(|e| format!("serialize direct_dnf wire: {e}"))
}

pub fn parse_direct_dnf_for_descriptor(
    raw: &str,
    desc: &SpecFrameDescriptor,
    allow_extract: bool,
) -> Result<DescriptorProposal, String> {
    let trimmed = raw.trim();
    let parsed: RawDirectDnf = match serde_json::from_str(trimmed) {
        Ok(p) => p,
        Err(_) if allow_extract => {
            let body = trimmed.rfind("</think>").map_or(trimmed, |i| trimmed[i + "</think>".len()..].trim());
            let obj = extract_balanced_json(body).ok_or_else(|| "no balanced JSON object".to_string())?;
            serde_json::from_str(obj).map_err(|e| format!("invalid direct_dnf JSON: {e}"))?
        }
        Err(e) => return Err(format!("invalid direct_dnf JSON: {e}")),
    };
    if parsed.precondition.len() > 8 || parsed.rule_dnf.len() > 8 {
        return Err("direct_dnf exceeds max 8 precondition atoms or clauses".into());
    }
    for a in &parsed.precondition { a.validate(desc)?; }
    for clause in &parsed.rule_dnf {
        if clause.len() > 8 { return Err("direct_dnf clause exceeds max 8 atoms".into()); }
        for a in clause { a.validate(desc)?; }
    }
    if parsed.status == ProposalStatus::Ground && parsed.rule_dnf.is_empty() {
        return Err("direct_dnf ground status requires non-empty rule_dnf".into());
    }
    Ok(DescriptorProposal {
        status: parsed.status,
        frame_digest: desc.digest_hex(),
        precondition: parsed.precondition,
        rule_dnf: parsed.rule_dnf,
    })
}

pub fn extract_balanced_json(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for (i, b) in s.as_bytes()[start..].iter().copied().enumerate() {
        if in_str {
            if esc { esc = false; } else if b == b'\\' { esc = true; } else if b == b'"' { in_str = false; }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => { depth -= 1; if depth == 0 { return Some(&s[start..=start + i]); } }
            _ => {}
        }
    }
    None
}
