use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    evidence: BTreeMap<String, String>,
    citations: Vec<(String, String)>,
}

#[derive(Serialize, PartialEq, Eq, Debug)]
struct BoundCitation {
    evidence_id: String,
    start_byte: usize,
    end_byte: usize,
}

fn bind(request: Request) -> Result<Vec<BoundCitation>, &'static str> {
    if request.citations.is_empty() || request.citations.len() > 4 {
        return Err("citation_count");
    }
    let mut seen = BTreeSet::new();
    let mut bound = Vec::with_capacity(request.citations.len());
    for (evidence_id, quote) in request.citations {
        let text = request
            .evidence
            .get(&evidence_id)
            .ok_or("unknown_evidence_id")?;
        if quote.trim().is_empty() || quote.len() > 512 {
            return Err("invalid_quote_length");
        }
        // Uniqueness includes overlapping matches, so the literal fixes one
        // byte range even when text contains a repeated character sequence.
        let mut starts = text
            .char_indices()
            .map(|(offset, _)| offset)
            .filter(|&offset| text[offset..].starts_with(&quote));
        let start_byte = starts.next().ok_or("quote_absent")?;
        if starts.next().is_some() {
            return Err("quote_ambiguous");
        }
        let end_byte = start_byte + quote.len();
        if !seen.insert((evidence_id.clone(), start_byte, end_byte)) {
            return Err("duplicate_citation");
        }
        bound.push(BoundCitation {
            evidence_id,
            start_byte,
            end_byte,
        });
    }
    Ok(bound)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const MAX_REQUEST: u64 = 32_768;
    let mut input = Vec::new();
    io::stdin().take(MAX_REQUEST + 1).read_to_end(&mut input)?;
    if input.len() as u64 > MAX_REQUEST {
        return Err("citation request is too large".into());
    }
    let request: Request = serde_json::from_slice(&input)?;
    let receipt = match bind(request) {
        Ok(citations) => serde_json::json!({"status": "bound", "citations": citations}),
        Err(reason) => serde_json::json!({"status": "unbound", "reason": reason}),
    };
    println!("{}", serde_json::to_string(&receipt)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str, id: &str, quote: &str) -> Request {
        Request {
            evidence: BTreeMap::from([("e0".to_owned(), text.to_owned())]),
            citations: vec![(id.to_owned(), quote.to_owned())],
        }
    }

    #[test]
    fn preserves_byte_offsets_after_unicode() {
        assert_eq!(
            bind(request("π: 12 km", "e0", "12 km")),
            Ok(vec![BoundCitation {
                evidence_id: "e0".into(),
                start_byte: 4,
                end_byte: 9,
            }])
        );
    }

    #[test]
    fn rejects_altered_text_and_unavailable_ids() {
        assert_eq!(
            bind(request("12 km", "e0", "12 kilometers")),
            Err("quote_absent")
        );
        assert_eq!(
            bind(request("12 km", "masked", "12 km")),
            Err("unknown_evidence_id")
        );
    }

    #[test]
    fn rejects_overlap_ambiguity_and_duplicate_citations() {
        assert_eq!(bind(request("aaaa", "e0", "aaa")), Err("quote_ambiguous"));
        let mut duplicate = request("12 km", "e0", "12 km");
        duplicate.citations.push(duplicate.citations[0].clone());
        assert_eq!(bind(duplicate), Err("duplicate_citation"));
    }
}
