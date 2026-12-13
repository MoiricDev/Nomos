use serde::Deserialize;
use std::error::Error;
use std::fmt::Write;
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    entity: String,
    predicate: String,
    value: String,
    scope: String,
    effective_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    id: String,
    status: String,
    claim: Claim,
    evidence: Vec<String>,
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn lines(text: &str) -> Vec<String> {
    let text: Vec<char> = text.chars().collect();
    text.chunks(44)
        .map(|chunk| escape(&chunk.iter().collect::<String>()))
        .collect()
}

fn diagram(proposals: &[Proposal]) -> Result<String, Box<dyn Error>> {
    if !(1..=2).contains(&proposals.len()) {
        return Err("expected one or two proposals".into());
    }
    let mut body = String::new();
    let mut top = 39;
    for proposal in proposals {
        let claim = &proposal.claim;
        if proposal.id.is_empty()
            || proposal.status != "proposed"
            || proposal.evidence.is_empty()
            || proposal.evidence.len() > 10
        {
            return Err("expected an identified evidence-bound proposal".into());
        }
        let meta = format!("{} · {} ms", claim.scope, claim.effective_ms);
        let evidence = proposal.evidence.join(", ");
        let mut y = top + 23;
        let mut labels = String::new();
        for (label, text) in [
            ("Entity", claim.entity.as_str()),
            ("Relation", &claim.predicate),
            ("Value", &claim.value),
            ("Scope/time", &meta),
            ("Report", &evidence),
        ] {
            if text.is_empty() || text.chars().any(char::is_control) {
                return Err("diagram field must be visible text".into());
            }
            write!(
                labels,
                "<text x=\"16\" y=\"{y}\" fill=\"#34506a\">{label}</text>"
            )?;
            for line in lines(text) {
                write!(labels, "<text x=\"108\" y=\"{y}\">{line}</text>")?;
                y += 17;
            }
        }
        let height = y - top - 2;
        write!(
            body,
            "<rect x=\"8\" y=\"{top}\" width=\"496\" height=\"{height}\" rx=\"6\" fill=\"#e7f0f9\"/>{labels}"
        )?;
        top += height + 8;
    }
    if top > 512 {
        return Err("diagram exceeds registered raster bounds".into());
    }
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"512\" height=\"{top}\" viewBox=\"0 0 512 {top}\">\n<rect width=\"512\" height=\"{top}\" fill=\"#fff\"/><text x=\"10\" y=\"25\" font-family=\"DejaVu Sans Mono\" font-size=\"18\" fill=\"#182d41\">Proposed claims</text><g font-family=\"DejaVu Sans Mono\" font-size=\"14\" fill=\"#182d41\">{body}</g>\n</svg>\n"
    ))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut bytes = Vec::new();
    io::stdin().take(4097).read_to_end(&mut bytes)?;
    if bytes.len() > 4096 {
        return Err("diagram input exceeds 4096 bytes".into());
    }
    let proposals: Vec<Proposal> = serde_json::from_slice(&bytes)?;
    print!("{}", diagram(&proposals)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn treats_claim_fields_as_literal_text() {
        let input = serde_json::from_str::<Vec<Proposal>>(
            r#"[{"id":"p","status":"proposed","claim":{"entity":"<node>&","predicate":"means","value":"φ","scope":"hypothesis","effective_ms":42},"evidence":["w0000.0"]}]"#,
        )
        .unwrap();
        let svg = diagram(&input).unwrap();
        assert!(svg.contains("&lt;node&gt;&amp;"));
        assert!(svg.contains("hypothesis · 42 ms"));
        assert!(svg.contains("w0000.0"));
        assert!(!svg.contains("<node>"));
    }
}
