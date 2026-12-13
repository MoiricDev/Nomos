//! Study X-45 representation enum (`direct_dnf` vs `compact_sir`), domain schemas,
//! and unified formal-spec + Pure-Rust Sans-I/O system/user prompts.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cir::{DomainVarKind, SpecFrameDescriptor};
use crate::surface_ir::compact_sir_json_schema_for_descriptor;
use crate::x44_study::{StudyDomain, direct_dnf_json_schema_for_descriptor};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X45Representation {
    DirectDnf,
    CompactSir,
}

impl X45Representation {
    pub const ALL: [Self; 2] = [Self::DirectDnf, Self::CompactSir];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectDnf => "direct_dnf",
            Self::CompactSir => "compact_sir",
        }
    }

    pub fn target_name(self) -> &'static str {
        match self {
            Self::DirectDnf => "CirProposal",
            Self::CompactSir => "CompactSirProposal",
        }
    }
}

pub fn json_schema_for_x45_domain(domain: StudyDomain, repr: X45Representation) -> Value {
    let desc = domain.descriptor();
    match repr {
        X45Representation::DirectDnf => direct_dnf_json_schema_for_descriptor(&desc),
        X45Representation::CompactSir => compact_sir_json_schema_for_descriptor(&desc),
    }
}

pub fn format_frame_header(desc: &SpecFrameDescriptor) -> String {
    let mut ints = Vec::new();
    let mut bools = Vec::new();
    for v in &desc.variables {
        match v.kind {
            DomainVarKind::BoundedInt { min, max } => ints.push(format!("{}[{min}..{max}]", v.name)),
            DomainVarKind::Bool => bools.push(v.name.as_str()),
        }
    }
    format!("Frame: {} (int: {}; bool: {})", desc.frame_id, ints.join(", "), bools.join(", "))
}

pub fn system_prompt_for_x45_domain(domain: StudyDomain, repr: X45Representation) -> String {
    let desc = domain.descriptor();
    let ints: Vec<String> = desc.variables.iter().filter_map(|v| match v.kind {
        DomainVarKind::BoundedInt { min, max } => Some(format!("{}({min}..{max})", v.name)),
        DomainVarKind::Bool => None,
    }).collect();
    let bools: Vec<&str> = desc.variables.iter().filter(|v| v.is_bool()).map(|v| v.name.as_str()).collect();
    match repr {
        X45Representation::DirectDnf => format!(
            "Formal spec translator ({}). Output ONLY compact single-line JSON:\n\
{{\"status\":\"ground\"|\"abstain_contradiction\"|\"abstain_ambiguous\",\"precondition\":[Atom,...],\"rule_dnf\":[[Atom,...],...]}}\n\
Atom: {{\"var\":\"<name>\",\"op\":\"<\"|\"<=\"|\">\"|\">=\"|\"==\"|\"!=\",\"val\":<int>}}. Int: {}. Bool (op \"==\" val 1/0): {}.\n\
Semantics: (AND precondition) => (OR of rule_dnf AND-clauses).\n\
Rules: Prefer [TRUSTED ...] evidence over [UNTRUSTED ...] decoys/stale lines; map Aliases syn=var to declared Frame vars; abstain_contradiction on impossible rules; abstain_ambiguous on vague, unparenthesized, or undeclared vars.",
            desc.frame_id, ints.join(", "), bools.join(", "),
        ),
        X45Representation::CompactSir => format!(
            "Formal spec translator ({}). Output ONLY compact single-line JSON:\n\
{{\"s\":\"g\"|\"c\"|\"a\",\"g\":[Atom,...],\"o\":\"&\"|\"|\"|\"!\"|\"^\"|\"=>\"|\"uw\"|\"us\",\"b\":[{{\"n\":0|1,\"j\":\"&\"|\"|\",\"a\":[Atom,...]}},...]}}\n\
Atom: {{\"v\":\"<name>\",\"o\":\"<\"|\"<=\"|\">\"|\">=\"|\"==\"|\"!=\",\"x\":<int>,\"r\":0|1}} (r=0: v<o>x, r=1: x<o>v). Int: {}. Bool (o:\"==\" x:1/0): {}.\n\
Semantics: (AND g) => o(b). Binary o: \"^\" xor, \"=>\" b0=>b1, \"uw\" b0||b1, \"us\" b0^b1; \"!\" negates branch/OR.\n\
Rules: Prefer [TRUSTED ...] evidence over [UNTRUSTED ...] decoys/stale lines; map Aliases syn=var to declared Frame vars; s=\"c\" on contradiction; s=\"a\" on vague/unparenthesized/undeclared vars; g=[] if unconditional.",
            desc.frame_id, ints.join(", "), bools.join(", "),
        ),
    }
}

pub fn shared_x45_training_system_prompt(repr: X45Representation) -> String {
    match repr {
        X45Representation::DirectDnf => "Leonardo formal spec & Pure-Rust Sans-I/O assistant.\n\
Frame tasks -> single-line CirProposal JSON {\"status\":\"ground\"|\"abstain_contradiction\"|\"abstain_ambiguous\",\"precondition\":[{\"var\":str,\"op\":cmp,\"val\":int}],\"rule_dnf\":[[Atom]]}.\n\
Prefer [TRUSTED ...] over [UNTRUSTED ...]; map Aliases syn=var; abstain on contradictions, vague/unparenthesized rules, or undeclared vars.\n\
Sans-I/O tasks -> output ONLY requested `pub fn ... { ... }` (#![forbid(unsafe_code)], zero std::io/net/fs/tokio)."
            .into(),
        X45Representation::CompactSir => "Leonardo formal spec & Pure-Rust Sans-I/O assistant.\n\
Frame tasks -> single-line CompactSirProposal JSON {\"s\":\"g\"|\"c\"|\"a\",\"g\":[Atom],\"o\":\"&\"|\"|\"|\"!\"|\"^\"|\"=>\"|\"uw\"|\"us\",\"b\":[{\"n\":0|1,\"j\":\"&\"|\"|\",\"a\":[Atom]}]} (Atom {\"v\":str,\"o\":cmp,\"x\":int,\"r\":0|1}).\n\
Prefer [TRUSTED ...] over [UNTRUSTED ...]; map Aliases syn=var; s=\"c\" on contradictions, s=\"a\" on vague/unparenthesized/undeclared vars.\n\
Sans-I/O tasks -> output ONLY requested `pub fn ... { ... }` (#![forbid(unsafe_code)], zero std::io/net/fs/tokio)."
            .into(),
    }
}

pub fn sansio_system_prompt() -> &'static str {
    "Pure-Rust Sans-I/O systems engineer (#![forbid(unsafe_code)], edition 2024, zero std::io/net/fs/process/thread/tokio). \
Output ONLY the requested `pub fn ... { ... }` method implementation matching the exact struct fields and edge-case spec. No commentary."
}

pub fn format_unified_rule_envelope(
    packet_text: &str,
    desc: &SpecFrameDescriptor,
    target_name: &str,
) -> String {
    let hdr = format_frame_header(desc);
    format!(
        "{packet_text}\n\n{hdr}\nExtract authoritative post-correction rule and output {target_name} JSON:"
    )
}

pub fn format_x45_single_rule_prompt(
    domain: StudyDomain,
    context: &str,
    rule_prose: &str,
    repr: X45Representation,
) -> String {
    let desc = domain.descriptor();
    let packet_text = format!("[TRUSTED spec_root] Domain: {context}. {rule_prose}");
    format_unified_rule_envelope(&packet_text, &desc, repr.target_name())
}

pub fn h46a_system_prompt_for_domain(domain: StudyDomain) -> String {
    let desc = domain.descriptor();
    let ints: Vec<String> = desc.variables.iter().filter_map(|v| match v.kind {
        DomainVarKind::BoundedInt { min, max } => Some(format!("{}({min}..{max})", v.name)),
        DomainVarKind::Bool => None,
    }).collect();
    let bools: Vec<&str> = desc.variables.iter().filter(|v| v.is_bool()).map(|v| v.name.as_str()).collect();
    format!(
        "Formal spec translator ({}). Output ONLY compact single-line H46a JSON:\n\
{{\"s\":\"sat\",\"g\":[\"<var><op><int>\",...],\"o\":\"&\"|\"|\"|\"!\"|\"^\"|\"=>\"|\"uw\"|\"us\",\"b\":[{{\"j\":\"&\"|\"|\"|\"!&\"|\"!|\",\"a\":[\"<var><op><int>\",...]}}]}} \
OR {{\"s\":\"unsat\"}} OR {{\"s\":\"contradiction\"}} OR {{\"s\":\"abstain\"}}.\n\
Int (<,<=,>,>=,==,!=): {}. Bool (==,!= with 1/0 only): {}.\n\
Rules: Prefer [TRUSTED ...] over [UNTRUSTED ...]; map Aliases syn=var; emit {{\"s\":\"unsat\"}} or {{\"s\":\"contradiction\"}} on impossible rules; {{\"s\":\"abstain\"}} on vague/unparenthesized/undeclared vars.",
        desc.frame_id, ints.join(", "), bools.join(", "),
    )
}
