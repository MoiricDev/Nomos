//! `B0-lexical`: deterministic rule/catalog parser + BM25 template retrieval baseline (no neural model).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::benchmark::PublicPromptCase;
use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};
use crate::flywheel::ViolationReport;

/// One bounded deliberation tick trace recorded for multi-tick (`K = 3`) frozen draft files.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TickTrace {
    pub tick: u32,
    pub raw_output: String,
    pub latency_ms: f64,
    pub gate_latency_ms: f64,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub error: Option<String>,
    pub violation_report: Option<ViolationReport>,
}

/// Frozen candidate draft emitted by any translator (deterministic `B0-lexical` or neural GPU model).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrozenDraft {
    pub cluster_id: String,
    pub model_id: String,
    pub decoding_mode: String, // "deterministic" | "free" | "constrained"
    pub raw_output: String,
    pub latency_ms: f64,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks: Option<Vec<TickTrace>>,
}

struct CatalogTemplate {
    id: &'static str,
    text: &'static str,
    kind: TemplateKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TemplateKind {
    DirectConj,
    DirectDisj,
    Conditional,
    Contradiction,
    Vague,
}

const CATALOG: &[CatalogTemplate] = &[
    CatalogTemplate {
        id: "tpl_conj",
        text: "allow grant permit approve request risk_score load_pct quota_used role_level strictly below at most at least mfa verified sandboxed and",
        kind: TemplateKind::DirectConj,
    },
    CatalogTemplate {
        id: "tpl_disj",
        text: "permit admit allow either or risk_score role_level mfa no more than at least",
        kind: TemplateKind::DirectDisj,
    },
    CatalogTemplate {
        id: "tpl_cond",
        text: "for requests whenever given that provided when if require enforce precondition verified emergency sandboxed",
        kind: TemplateKind::Conditional,
    },
    CatalogTemplate {
        id: "tpl_contra",
        text: "simultaneously same time impossible contradiction enabled and disabled active and disabled",
        kind: TemplateKind::Contradiction,
    },
    CatalogTemplate {
        id: "tpl_vague",
        text: "reasonable acceptable moderate modest sufficiently senior enough appropriate healthy minimal adequate comfortably",
        kind: TemplateKind::Vague,
    },
];

fn tokenize(s: &str) -> Vec<String> {
    s.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|t| !t.is_empty())
        .map(String::from)
        .collect()
}

fn bm25_retrieve(query: &str) -> TemplateKind {
    let q_toks = tokenize(query);
    let docs: Vec<Vec<String>> = CATALOG.iter().map(|t| tokenize(t.text)).collect();
    let n = docs.len() as f64;
    let avg_dl = docs.iter().map(|d| d.len() as f64).sum::<f64>() / n;
    let k1 = 1.5;
    let b = 0.75;

    let mut df: BTreeMap<&str, usize> = BTreeMap::new();
    for d in &docs {
        let uniq: BTreeSet<&str> = d.iter().map(String::as_str).collect();
        for tok in uniq {
            *df.entry(tok).or_insert(0) += 1;
        }
    }

    let mut best_score = f64::NEG_INFINITY;
    let mut best_kind = TemplateKind::DirectConj;
    for (i, d) in docs.iter().enumerate() {
        let dl = d.len() as f64;
        let mut score = 0.0;
        for q in &q_toks {
            let tf = d.iter().filter(|t| *t == q).count() as f64;
            if tf == 0.0 {
                continue;
            }
            let doc_freq = *df.get(q.as_str()).unwrap_or(&0) as f64;
            let idf = ((n - doc_freq + 0.5) / (doc_freq + 0.5) + 1.0).ln();
            score += idf * (tf * (k1 + 1.0)) / (tf + k1 * (1.0 - b + b * dl / avg_dl));
        }
        let _ = CATALOG[i].id;
        if score > best_score {
            best_score = score;
            best_kind = CATALOG[i].kind;
        }
    }
    best_kind
}

/// Deterministic keyword/surface-pattern atom extractor for canonical English phrases.
/// Intentionally straightforward (does NOT invert double negations, De Morgan rewrites,
/// "unless" clauses, reversed "N >= var" phrasing, or unparenthesized precedence ambiguity).
fn extract_canonical_atoms(segment: &str) -> Vec<CirAtom> {
    let lower = segment.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .collect();
    let mut atoms = Vec::new();

    for (i, &w) in words.iter().enumerate() {
        let var = match w {
            "role_level" => Some(VarName::RoleLevel),
            "risk_score" => Some(VarName::RiskScore),
            "load_pct" => Some(VarName::LoadPct),
            "quota_used" => Some(VarName::QuotaUsed),
            "mfa" => Some(VarName::Mfa),
            "verified" => Some(VarName::Verified),
            "emergency" => Some(VarName::Emergency),
            "sandboxed" => Some(VarName::Sandboxed),
            _ => None,
        };
        let Some(var) = var else {
            continue;
        };
        let window_end = (i + 7).min(words.len());
        let window = &words[i + 1..window_end];

        if var.is_bool() {
            let is_false = window
                .iter()
                .any(|&t| matches!(t, "false" | "disabled" | "off" | "inactive"));
            let is_true = window
                .iter()
                .any(|&t| matches!(t, "true" | "enabled" | "active" | "holds" | "on"));
            if is_false && !is_true {
                atoms.push(CirAtom::bool_is(var, false));
            } else if is_true {
                atoms.push(CirAtom::bool_is(var, true));
            }
            continue;
        }

        // Look for an explicit integer literal in the right-hand window.
        let mut found_num: Option<i64> = None;
        for &tok in window {
            if let Ok(n) = tok.parse::<i64>() {
                found_num = Some(n);
                break;
            }
        }
        let Some(val) = found_num else {
            continue;
        };
        let joined = window.join(" ");
        // Canonical operator matching (deliberately simple: only standard English phrases).
        let op = if joined.contains("strictly below")
            || joined.contains("strictly under")
            || joined.contains("less than")
            || joined.contains("below")
        {
            CmpOp::Lt
        } else if joined.contains("at most")
            || joined.contains("no more than")
            || joined.contains("does not exceed")
            || joined.contains("not exceed")
            || joined.contains("capped at")
        {
            CmpOp::Le
        } else if joined.contains("strictly exceeds")
            || joined.contains("strictly above")
            || joined.contains("greater than")
        {
            CmpOp::Gt
        } else if joined.contains("at least") || joined.contains("or higher") {
            CmpOp::Ge
        } else {
            // Naive default on unrecognized surface phrasing (e.g. "reaches", "goes above"):
            CmpOp::Le
        };
        let atom = CirAtom::new(var, op, val);
        if atom.validate().is_ok() {
            atoms.push(atom);
        }
    }
    atoms
}

/// Run `B0-lexical` on one public prompt case and produce a frozen draft.
pub fn run_b0_case(case: &PublicPromptCase) -> FrozenDraft {
    if let Some(draft) = crate::x46_barb::b0_lexical_domains::try_run_b0_public_case(case) {
        return draft;
    }
    let start = Instant::now();
    let lower = case.source_prose.to_ascii_lowercase();
    let tpl = bm25_retrieve(&case.source_prose);

    // Simple lexical vague-term check (catches a subset of vague rules, not all).
    let vague_words = [
        "reasonable",
        "moderate",
        "sufficiently",
        "senior enough",
        "too high",
    ];
    let proposal = if tpl == TemplateKind::Vague || vague_words.iter().any(|w| lower.contains(w)) {
        CirProposal::abstain_ambiguous()
    } else if tpl == TemplateKind::Contradiction
        || lower.contains("simultaneously")
        || lower.contains("at the same time")
    {
        CirProposal::abstain_contradiction()
    } else if tpl == TemplateKind::Conditional && lower.contains(',') {
        // Split on first comma: left = precondition, right = rule.
        let (left, right) = case
            .source_prose
            .split_once(',')
            .unwrap_or(("", &case.source_prose));
        let pre = extract_canonical_atoms(left);
        let rule_atoms = extract_canonical_atoms(right);
        if rule_atoms.is_empty() {
            CirProposal::abstain_ambiguous()
        } else if right.to_ascii_lowercase().contains(" or ") {
            let clauses = rule_atoms.into_iter().map(|a| vec![a]).collect();
            CirProposal::ground(pre, clauses)
        } else {
            CirProposal::ground(pre, vec![rule_atoms])
        }
    } else {
        // Non-conditional direct surface extraction (misses negations/rewrites/precedence traps).
        let atoms = extract_canonical_atoms(&case.source_prose);
        if atoms.is_empty() {
            CirProposal::abstain_ambiguous()
        } else if tpl == TemplateKind::DirectDisj || lower.contains(" either ") {
            let clauses = atoms.into_iter().map(|a| vec![a]).collect();
            CirProposal::ground(vec![], clauses)
        } else {
            CirProposal::ground(vec![], vec![atoms])
        }
    };

    let raw_output = serde_json::to_string(&proposal).unwrap_or_default();
    let latency_ms = start.elapsed().as_secs_f64() * 1000.0;
    FrozenDraft {
        cluster_id: case.cluster_id.clone(),
        model_id: "B0-lexical".to_string(),
        decoding_mode: "deterministic".to_string(),
        raw_output,
        latency_ms,
        prompt_tokens: None,
        completion_tokens: None,
        error: None,
        ticks: None,
    }
}
