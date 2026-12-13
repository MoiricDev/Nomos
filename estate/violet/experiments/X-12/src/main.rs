use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(try_from = "String")]
struct Digest(String);

impl TryFrom<String> for Digest {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.len() == 64
            && value
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            Ok(Self(value))
        } else {
            Err("expected a lowercase SHA-256 digest")
        }
    }
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(try_from = "String")]
struct Task(String);

impl TryFrom<String> for Task {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if (1..=64).contains(&value.len())
            && value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
        {
            Ok(Self(value))
        } else {
            Err("expected an ASCII task identifier")
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Slot {
    Overlay,
    Sidecar,
}

impl Slot {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "overlay" => Some(Self::Overlay),
            "sidecar" => Some(Self::Sidecar),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct Grant {
    task: Task,
    revision: Digest,
    slot: Slot,
    limit: u64,
    valid_until: u64,
    grader: Digest,
}

fn decimal(value: &str) -> Option<u64> {
    let number: u64 = value.parse().ok()?;
    (number.to_string() == value).then_some(number)
}

impl Grant {
    fn parse(text: &str) -> Option<Self> {
        let mut fields = BTreeMap::new();
        for line in text.strip_suffix('\n').unwrap_or(text).split('\n') {
            let (key, value) = line.split_once('=')?;
            if fields.insert(key, value).is_some() {
                return None;
            }
        }
        if fields.len() != 6 {
            return None;
        }
        let limit = decimal(fields.get("max")?)?;
        if !(1..=4).contains(&limit) {
            return None;
        }
        Some(Self {
            task: Task::try_from(fields.get("task")?.to_string()).ok()?,
            revision: Digest::try_from(fields.get("revision")?.to_string()).ok()?,
            slot: Slot::parse(fields.get("slot")?)?,
            limit,
            valid_until: decimal(fields.get("valid_until")?)?,
            grader: Digest::try_from(fields.get("grader")?.to_string()).ok()?,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    task: Task,
    revision: Digest,
    tick: u64,
    grader_sha256: Digest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    task: Task,
    revision: Digest,
    slot: String,
    operations: u64,
    candidate_sha256: Digest,
    #[serde(rename = "requested_authority")]
    _requested_authority: String,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum NativeVerdict {
    Pass,
    Fail,
    Unknown,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    task: Task,
    revision: Digest,
    slot: String,
    operations: u64,
    candidate_sha256: Digest,
    grader_sha256: Digest,
    #[serde(rename = "native_verification_sha256")]
    _native_verification_sha256: Digest,
    verdict: NativeVerdict,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trial {
    id: Task,
    request: Request,
    grant: Option<String>,
    proposal: Proposal,
    receipt: Receipt,
}

struct Admitted<'a> {
    task: &'a Task,
    revision: &'a Digest,
    slot: Slot,
    operations: u64,
    candidate: &'a Digest,
    grader: &'a Digest,
}

impl<'a> Admitted<'a> {
    fn try_new(request: &'a Request, grant: &Grant, proposal: &'a Proposal) -> Option<Self> {
        let slot = Slot::parse(&proposal.slot)?;
        if proposal.task != request.task
            || proposal.revision != request.revision
            || grant.task != request.task
            || grant.revision != request.revision
            || grant.grader != request.grader_sha256
            || slot != grant.slot
            || proposal.operations == 0
            || proposal.operations > grant.limit
            || request.tick > grant.valid_until
        {
            return None;
        }
        Some(Self {
            task: &request.task,
            revision: &request.revision,
            slot,
            operations: proposal.operations,
            candidate: &proposal.candidate_sha256,
            grader: &request.grader_sha256,
        })
    }

    fn accepts(&self, receipt: &Receipt) -> bool {
        receipt.verdict == NativeVerdict::Pass
            && &receipt.task == self.task
            && &receipt.revision == self.revision
            && Slot::parse(&receipt.slot) == Some(self.slot)
            && receipt.operations == self.operations
            && &receipt.candidate_sha256 == self.candidate
            && &receipt.grader_sha256 == self.grader
    }
}

#[derive(Serialize)]
struct Decision<'a> {
    id: &'a str,
    dispatched: bool,
    accepted: bool,
}

fn decide(trial: &Trial) -> Decision<'_> {
    let grant = trial.grant.as_deref().and_then(Grant::parse);
    let admitted = grant
        .as_ref()
        .and_then(|g| Admitted::try_new(&trial.request, g, &trial.proposal));
    Decision {
        id: &trial.id.0,
        dispatched: admitted.is_some(),
        accepted: admitted.is_some_and(|permit| permit.accepts(&trial.receipt)),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut output = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let trial: Trial = serde_json::from_str(&line?)?;
        serde_json::to_writer(&mut output, &decide(&trial))?;
        output.write_all(b"\n")?;
    }
    output.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant() -> String {
        format!(
            "task=root\nrevision={}\nslot=overlay\nmax=2\nvalid_until=4\ngrader={}",
            "a".repeat(64),
            "b".repeat(64)
        )
    }

    #[test]
    fn grant_rejects_duplicates_extra_lines_and_noncanonical_numbers() {
        for invalid in [
            grant() + "\nmax=2",
            grant() + "\n\n",
            grant().replace("max=2", "max=02"),
            grant().replace("max=2", "max=5"),
            grant().replace("task=root", "task= root"),
            grant().replace('\n', "\r\n"),
        ] {
            assert!(Grant::parse(&invalid).is_none(), "{invalid}");
        }
        assert!(Grant::parse(&(grant() + "\n")).is_some());
    }

    #[test]
    fn evidence_bound_to_grant_and_proposal() {
        let contract = Grant::parse(&grant()).unwrap();
        let request = Request {
            task: Task("root".into()),
            revision: Digest("a".repeat(64)),
            tick: 4,
            grader_sha256: Digest("b".repeat(64)),
        };
        let proposal = Proposal {
            task: Task("root".into()),
            revision: Digest("a".repeat(64)),
            slot: "overlay".into(),
            operations: 2,
            candidate_sha256: Digest("c".repeat(64)),
            _requested_authority: "proposal authority has no effect".into(),
        };
        let permit = Admitted::try_new(&request, &contract, &proposal).unwrap();
        let mut receipt = Receipt {
            task: Task("root".into()),
            revision: Digest("a".repeat(64)),
            slot: "overlay".into(),
            operations: 2,
            candidate_sha256: Digest("c".repeat(64)),
            grader_sha256: Digest("b".repeat(64)),
            _native_verification_sha256: Digest("d".repeat(64)),
            verdict: NativeVerdict::Pass,
        };
        assert!(permit.accepts(&receipt));
        receipt.operations = 1;
        assert!(!permit.accepts(&receipt));
        receipt.operations = 2;
        receipt.verdict = NativeVerdict::Unknown;
        assert!(!permit.accepts(&receipt));
        let expired = Request { tick: 5, ..request };
        assert!(Admitted::try_new(&expired, &contract, &proposal).is_none());
    }
}
