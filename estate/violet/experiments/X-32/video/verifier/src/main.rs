use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Claim {
    Quantity {
        subject: String,
        value: String,
        unit: String,
        conditions: Vec<String>,
    },
    Rule {
        subject: String,
        operation: String,
        parameters: BTreeMap<String, String>,
        input_unit: String,
        output_unit: String,
        conditions: Vec<String>,
    },
}

impl Claim {
    fn subject(&self) -> &str {
        match self {
            Self::Quantity { subject, .. } | Self::Rule { subject, .. } => subject,
        }
    }

    fn normalize(&mut self) -> Option<()> {
        let conditions = match self {
            Self::Quantity {
                subject,
                value,
                unit,
                conditions,
            } => {
                *subject = label(subject)?;
                *value = decimal(value)?;
                *unit = label(unit)?;
                conditions
            }
            Self::Rule {
                subject,
                operation,
                parameters,
                input_unit,
                output_unit,
                conditions,
            } => {
                *subject = label(subject)?;
                *input_unit = label(input_unit)?;
                *output_unit = label(output_unit)?;
                let expected: &[&str] = match operation.as_str() {
                    "affine" => &["multiplier", "offset"],
                    "divide" => &["divisor"],
                    "power" => &["base"],
                    "scale" => &["factor"],
                    "add" => &["constant"],
                    "reciprocal" => &["numerator"],
                    _ => return None,
                };
                if !parameters
                    .keys()
                    .map(String::as_str)
                    .eq(expected.iter().copied())
                {
                    return None;
                }
                for value in parameters.values_mut() {
                    *value = decimal(value)?;
                }
                if operation == "divide" && parameters["divisor"] == "0" {
                    return None;
                }
                conditions
            }
        };
        if conditions.len() > 6 {
            return None;
        }
        for condition in conditions.iter_mut() {
            *condition = label(condition)?;
        }
        conditions.sort();
        if conditions.windows(2).any(|pair| pair[0] == pair[1]) {
            return None;
        }
        Some(())
    }
}

fn label(value: &str) -> Option<String> {
    if value.is_empty() || value.len() > 128 || value.chars().any(char::is_control) {
        return None;
    }
    let trimmed = value.split_whitespace().collect::<Vec<_>>().join(" ");
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

// Decimal comparison is exact. Units and scale qualifiers remain separate.
fn decimal(value: &str) -> Option<String> {
    if value.is_empty() || value.len() > 40 {
        return None;
    }
    let negative = value.starts_with('-');
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty()
        || digits.ends_with('.')
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole = whole.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    let sign = if negative && (!whole.is_empty() || !fraction.is_empty()) {
        "-"
    } else {
        ""
    };
    let whole = if whole.is_empty() { "0" } else { whole };
    Some(if fraction.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fraction}")
    })
}

#[derive(Deserialize, Serialize, PartialEq, Eq, Clone)]
#[serde(deny_unknown_fields)]
struct Span {
    source_id: String,
    media_sha256: String,
    start_ms: u64,
    end_ms: u64,
    modality: String,
    text: String,
}

impl Span {
    fn valid(&self) -> bool {
        self.source_id.len() == 11
            && self
                .source_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
            && self.media_sha256.len() == 64
            && self
                .media_sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            && self.start_ms < self.end_ms
            && self.end_ms <= 7_200_000
            && matches!(self.modality.as_str(), "speech" | "vision")
            && !self.text.trim().is_empty()
            && self.text.len() <= 2400
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.source_id == other.source_id
            && self.media_sha256 == other.media_sha256
            && self.modality == other.modality
            && self.start_ms < other.end_ms
            && other.start_ms < self.end_ms
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    id: String,
    span: Span,
    claims: Vec<Claim>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    card: Card,
    reports: Vec<Span>,
    proposal: Option<serde_json::Value>,
    malformed: bool,
}

#[derive(Serialize)]
struct Receipt {
    verdict: &'static str,
    reason: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    accepted: Option<Accepted>,
}

#[derive(Serialize)]
struct Accepted {
    card_id: String,
    span: Span,
    claim: Claim,
    reports: Vec<Span>,
}

fn outcome(verdict: &'static str, reason: &'static str) -> Receipt {
    Receipt {
        verdict,
        reason,
        accepted: None,
    }
}

fn verify(mut request: Request) -> Result<Receipt, &'static str> {
    let card = &mut request.card;
    if !card.span.valid()
        || label(&card.id).is_none()
        || card.claims.is_empty()
        || card.claims.len() > 6
    {
        return Err("invalid trusted card");
    }
    let mut keys = BTreeSet::new();
    for claim in &mut card.claims {
        claim.normalize().ok_or("invalid claim on trusted card")?;
        let key = serde_json::to_string(claim).map_err(|_| "invalid trusted claim")?;
        if !keys.insert(key) {
            return Err("duplicate trusted claim");
        }
    }
    if request.reports.is_empty() {
        return Ok(outcome("unknown", "observation_unavailable"));
    }
    if request.reports.len() > 4
        || request
            .reports
            .iter()
            .any(|report| !report.valid() || !card.span.overlaps(report))
    {
        return Ok(outcome("fail", "observation_span_mismatch"));
    }
    if request.malformed {
        return Ok(outcome("fail", "malformed_proposal"));
    }
    let Some(proposal) = request.proposal else {
        return Ok(outcome("unknown", "no_claim_proposed"));
    };
    let Ok(mut proposed) = serde_json::from_value::<Claim>(proposal) else {
        return Ok(outcome("fail", "malformed_claim"));
    };
    if proposed.normalize().is_none() {
        return Ok(outcome("fail", "invalid_claim_type_or_value"));
    }
    if card.claims.contains(&proposed) {
        return Ok(Receipt {
            verdict: "pass",
            reason: "trusted_card_match",
            accepted: Some(Accepted {
                card_id: card.id.clone(),
                span: card.span.clone(),
                claim: proposed,
                reports: request.reports,
            }),
        });
    }
    if card
        .claims
        .iter()
        .any(|claim| claim.subject() == proposed.subject())
    {
        return Ok(outcome("fail", "trusted_card_disagrees"));
    }
    Ok(outcome("unknown", "subject_not_covered"))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const MAX_REQUEST: u64 = 32_768;
    let mut input = Vec::new();
    io::stdin().take(MAX_REQUEST + 1).read_to_end(&mut input)?;
    if input.len() as u64 > MAX_REQUEST {
        return Err("verification request is too large".into());
    }
    let request = serde_json::from_slice(&input)?;
    let receipt = verify(request)?;
    println!("{}", serde_json::to_string(&receipt)?);
    Ok(())
}
