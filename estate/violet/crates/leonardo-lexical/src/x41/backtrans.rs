//! Deterministic AST-to-English back-translation, lexical coverage scoring,
//! and strict witness-judge prompting for Study X-41.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use leonardo_verify::z3_adapter::SmtVal;
use serde_json::{Value, json};

use crate::admission::source_audit::extract_surface_atoms_for_audit;
use crate::benchmark::PublicPromptCase;
use crate::cir::{CirAtom, CirProposal, CmpOp, ProposalStatus, VarName};

fn var_label(var: VarName) -> &'static str {
    match var {
        VarName::RoleLevel => "role level",
        VarName::RiskScore => "risk score",
        VarName::LoadPct => "load percentage",
        VarName::QuotaUsed => "quota used",
        VarName::Mfa => "MFA",
        VarName::Verified => "user verification",
        VarName::Emergency => "emergency mode",
        VarName::Sandboxed => "sandboxed session",
    }
}

fn render_bool_atom(atom: &CirAtom) -> String {
    let name = atom.var.as_str();
    let mut t_map = BTreeMap::new();
    t_map.insert(name.to_string(), SmtVal::Bool(true));
    let mut f_map = BTreeMap::new();
    f_map.insert(name.to_string(), SmtVal::Bool(false));
    let on_t = atom.eval(&t_map);
    let on_f = atom.eval(&f_map);
    let label = var_label(atom.var);
    match (on_t, on_f) {
        (true, false) => format!("{label} is enabled"),
        (false, true) => format!("{label} is disabled"),
        (true, true) => format!("{label} is unconstrained (tautology)"),
        (false, false) => format!("{label} is self-contradictory (unsatisfiable)"),
    }
}

/// Deterministically renders a typed `CirAtom` into clear English.
pub fn render_atom_english(atom: &CirAtom) -> String {
    if atom.var.is_bool() {
        return render_bool_atom(atom);
    }
    let label = var_label(atom.var);
    let rel = match atom.op {
        CmpOp::Lt => "is strictly less than",
        CmpOp::Le => "is at most",
        CmpOp::Gt => "is strictly greater than",
        CmpOp::Ge => "is at least",
        CmpOp::Eq => "equals",
        CmpOp::Ne => "does not equal",
    };
    format!("{label} {rel} {}", atom.val)
}

/// Deterministically renders a full `CirProposal` into structured English.
pub fn render_cir_english(prop: &CirProposal) -> String {
    match prop.status {
        ProposalStatus::AbstainContradiction => {
            "ABSTAIN (contradiction in source policy).".to_string()
        }
        ProposalStatus::AbstainAmbiguous => {
            "ABSTAIN (ambiguous or underspecified source policy).".to_string()
        }
        ProposalStatus::Ground => {
            let pre = if prop.precondition.is_empty() {
                "Whenever applicable (unconditional)".to_string()
            } else {
                let parts: Vec<String> = prop.precondition.iter().map(render_atom_english).collect();
                format!("When {}", parts.join(" AND "))
            };
            let rule = if prop.rule_dnf.is_empty() {
                "never (deny all)".to_string()
            } else {
                let clauses: Vec<String> = prop
                    .rule_dnf
                    .iter()
                    .map(|cl| {
                        if cl.is_empty() {
                            "always".to_string()
                        } else if cl.len() == 1 {
                            render_atom_english(&cl[0])
                        } else {
                            let inner: Vec<String> = cl.iter().map(render_atom_english).collect();
                            format!("({})", inner.join(" AND "))
                        }
                    })
                    .collect();
                clauses.join(" OR ")
            };
            format!("{pre}: grant iff {rule}.")
        }
    }
}

/// Renders a concrete SMT domain point `u*` sorted canonically by `VarName::ALL`.
pub fn render_witness_values(witness: &BTreeMap<String, SmtVal>) -> String {
    let mut parts = Vec::new();
    for var in VarName::ALL {
        if let Some(val) = witness.get(var.as_str()) {
            let s = match val {
                SmtVal::Int(n) => format!("{}={n}", var.as_str()),
                SmtVal::Bool(b) => format!("{}={b}", var.as_str()),
            };
            parts.push(s);
        }
    }
    parts.join(", ")
}

fn eval_outcome_tag(prop: &CirProposal, witness: &BTreeMap<String, SmtVal>) -> &'static str {
    if !prop.eval_precondition(witness) {
        "PRECONDITION_FALSE (spec implication trivially satisfied)"
    } else if prop.eval_rule(witness) {
        "GRANT (rule=true)"
    } else {
        "DENY (rule=false)"
    }
}

/// Renders a separating witness `u*` showing both candidates' concrete evaluations.
pub fn render_witness_english(
    witness: &BTreeMap<String, SmtVal>,
    cand_a: &CirProposal,
    cand_b: &CirProposal,
) -> String {
    format!(
        "Input u* = [{}]: Candidate A => {}; Candidate B => {}",
        render_witness_values(witness),
        eval_outcome_tag(cand_a, witness),
        eval_outcome_tag(cand_b, witness),
    )
}

/// Structural AST complexity tie-breaker (lower is simpler).
pub fn ast_complexity(prop: &CirProposal) -> usize {
    let pre = prop.precondition.len();
    let atoms: usize = prop.rule_dnf.iter().map(Vec::len).sum();
    pre + atoms + prop.rule_dnf.len()
}

fn extract_prose_ints(prose: &str) -> BTreeSet<i64> {
    let mut out = BTreeSet::new();
    for raw in prose.split(|c: char| !c.is_ascii_digit() && c != '-') {
        if !raw.is_empty() && raw != "-" && let Ok(n) = raw.parse::<i64>() {
            out.insert(n);
        }
    }
    out
}

/// Zero-inference deterministic lexical grounding score (higher is better).
pub fn lexical_coverage_score(case: &PublicPromptCase, prop: &CirProposal) -> i64 {
    if prop.status != ProposalStatus::Ground {
        return i64::MIN / 2;
    }
    let surface_atoms = extract_surface_atoms_for_audit(&case.source_prose);
    let prose_ints = extract_prose_ints(&case.source_prose);
    let expected_vars: BTreeSet<VarName> = surface_atoms.iter().map(|a| a.var).collect();
    let prop_atoms: Vec<&CirAtom> = prop
        .precondition
        .iter()
        .chain(prop.rule_dnf.iter().flat_map(|c| c.iter()))
        .collect();
    let prop_vars: BTreeSet<VarName> = prop_atoms.iter().map(|a| a.var).collect();

    let mut score: i64 = 0;
    for v in &expected_vars {
        if prop_vars.contains(v) {
            score += 40;
        } else {
            score -= 35;
        }
    }
    for v in &prop_vars {
        if !expected_vars.contains(v) {
            score -= 40;
        }
    }

    for sa in &surface_atoms {
        if prop_atoms.contains(&sa) {
            score += 25;
        } else if !sa.var.is_bool()
            && prop_atoms
                .iter()
                .any(|pa| pa.var == sa.var && (pa.val - sa.val).abs() <= 1)
        {
            score += 10;
        }
    }

    let mut prop_ints = BTreeSet::new();
    for pa in &prop_atoms {
        if pa.var.is_bool() {
            continue;
        }
        prop_ints.insert(pa.val);
        if prose_ints.contains(&pa.val) {
            score += 12;
        } else if prose_ints.iter().any(|&n| (n - pa.val).abs() == 1) {
            score += 4;
        } else {
            score -= 30;
        }
    }

    for &n in &prose_ints {
        if prop_ints.contains(&n) || prop_ints.iter().any(|&m| (m - n).abs() == 1) {
            score += 10;
        } else {
            score -= 15;
        }
    }

    let lower = case.source_prose.to_ascii_lowercase();
    let has_cond_cue = lower.starts_with("when ")
        || lower.starts_with("if ")
        || lower.contains(" only when ")
        || lower.contains(" provided ");
    if has_cond_cue && !prop.precondition.is_empty() {
        score += 8;
    }
    score
}

/// Tight LLGuidance-compatible schema for the conditional witness judge (`<= 5` choices).
pub fn witness_judge_json_schema(num_candidates: usize) -> Value {
    let mut choices: Vec<Value> = (0..num_candidates)
        .map(|i| Value::String(format!("CANDIDATE_{i}")))
        .collect();
    choices.push(Value::String("ABSTAIN_CONTRADICTION".to_string()));
    choices.push(Value::String("ABSTAIN_AMBIGUOUS".to_string()));
    json!({
        "type": "object",
        "properties": {
            "choice": {
                "type": "string",
                "enum": choices
            }
        },
        "required": ["choice"],
        "additionalProperties": false
    })
}

/// Formats the system and user prompts for the frozen LLM witness judge.
pub fn format_witness_judge_prompt(
    case: &PublicPromptCase,
    reps: &[&CirProposal],
    vote_counts: &[usize],
    witnesses: &[(usize, usize, BTreeMap<String, SmtVal>)],
    abstain_votes: (usize, usize),
) -> (String, String) {
    let sys = "You are a strict formal policy verifier. Given a source rule, candidate CIR \
               policies with deterministic English translations, and concrete Z3 separating \
               witnesses u* where candidates disagree, select the unique candidate whose truth \
               table matches the source rule, or ABSTAIN_* if the source rule itself is \
               contradictory or ambiguous. Respond ONLY with JSON matching the schema.";

    let mut body = format!(
        "Domain: {}\nSource Rule: {}\n",
        case.domain_context, case.source_prose
    );
    if abstain_votes.0 > 0 || abstain_votes.1 > 0 {
        body.push_str(&format!(
            "Abstain votes among drafts: contradiction={}, ambiguous={}\n",
            abstain_votes.0, abstain_votes.1
        ));
    }
    body.push_str("\nEquivalence Classes:\n");
    for (idx, (&rep, &votes)) in reps.iter().zip(vote_counts.iter()).enumerate() {
        let cir_json = serde_json::to_string(rep).unwrap_or_default();
        body.push_str(&format!(
            "- CANDIDATE_{idx} (votes={votes}): {}\n  CIR: {cir_json}\n",
            render_cir_english(rep)
        ));
    }
    if !witnesses.is_empty() {
        body.push_str("\nZ3 Separating Witnesses:\n");
        for (a, b, u) in witnesses {
            if let (Some(&ra), Some(&rb)) = (reps.get(*a), reps.get(*b)) {
                body.push_str(&format!(
                    "- Between CANDIDATE_{a} and CANDIDATE_{b} at u* = [{}]:\n  CANDIDATE_{a}: {}\n  CANDIDATE_{b}: {}\n",
                    render_witness_values(u),
                    eval_outcome_tag(ra, u),
                    eval_outcome_tag(rb, u),
                ));
            }
        }
    }
    body.push_str("\nEmit the JSON {\"choice\": ...} now:");
    (sys.to_string(), body)
}
