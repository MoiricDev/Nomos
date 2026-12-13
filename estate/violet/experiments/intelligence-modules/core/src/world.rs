//! Evidence and belief transitions for a timecoded world. The host owns I/O and verifier identity.
use crate::Outcome;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

const MAX_TEXT: usize = 8192;
const MAX_REFERENCES: usize = 16;
pub const MAX_VIEW_BYTES: usize = 32768;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub source: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub object_sha256: String,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Observed,
    Explanation,
    Assumption,
    Hypothesis,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub entity: String,
    pub predicate: String,
    pub value: Option<String>,
    pub scope: Scope,
    pub effective_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub id: String,
    pub observed_ms: u64,
    pub data: EventData,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventData {
    Observe {
        span: Span,
        modality: String,
        text: Option<String>,
    },
    Propose {
        claim: Claim,
        evidence: Vec<String>,
    },
    Review {
        proposal: String,
        verifier: String,
        accepted: bool,
        evidence: Vec<String>,
        supersedes: Option<String>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub entity: String,
    pub predicate: String,
    pub scope: Scope,
    pub at_ms: u64,
    pub max_bytes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Known,
    Unknown,
    Conflict,
    OutOfBudget,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Support {
    pub review: String,
    pub proposal: String,
    pub observations: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub status: Decision,
    pub value: Option<String>,
    pub support: Vec<Support>,
}

impl View {
    fn empty(status: Decision) -> Self {
        Self {
            status,
            value: None,
            support: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Admission {
    Appended,
    Duplicate,
}

type Binding = (String, String, Scope);

/// Verified revisions are indexed separately from proposals. Prior accepted claims remain replayable.
#[derive(Default)]
pub struct World {
    events: BTreeMap<String, Event>,
    last_observed_ms: Option<u64>,
    by_binding: BTreeMap<Binding, Vec<String>>,
    review_by_proposal: BTreeMap<String, String>,
    successor: BTreeMap<String, String>,
    scan_journal: bool,
}

fn valid_name(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}

fn valid_text(value: Option<&str>) -> bool {
    value.is_none_or(|text| !text.is_empty() && text.len() <= MAX_TEXT)
}

impl Claim {
    fn binding(&self) -> Binding {
        (self.entity.clone(), self.predicate.clone(), self.scope)
    }
}

impl World {
    /// Keep admission and provenance rules fixed. Recover facts by scanning history.
    pub fn guarded_timestamp_scan() -> Self {
        Self {
            scan_journal: true,
            ..Self::default()
        }
    }

    pub fn apply(&mut self, event: Event) -> Outcome<Admission> {
        if let Some(prior) = self.events.get(&event.id) {
            return if prior == &event {
                Ok(Admission::Duplicate)
            } else {
                Err("event ID already identifies different content".into())
            };
        }
        if !valid_name(&event.id)
            || self
                .last_observed_ms
                .is_some_and(|ms| event.observed_ms < ms)
        {
            return Err("invalid event ID or event time moved backward".into());
        }

        match &event.data {
            EventData::Observe {
                span,
                modality,
                text,
            } => {
                if !valid_name(&span.source)
                    || span.start_ms >= span.end_ms
                    || span.end_ms > event.observed_ms
                    || !is_digest(&span.object_sha256)
                    || !valid_name(modality)
                    || !valid_text(text.as_deref())
                {
                    return Err("invalid observation span, timestamp or content".into());
                }
            }
            EventData::Propose { claim, evidence } => {
                if !valid_name(&claim.entity)
                    || !valid_name(&claim.predicate)
                    || !valid_text(claim.value.as_deref())
                    || claim.effective_ms > event.observed_ms
                {
                    return Err("invalid claim".into());
                }
                self.support_spans(evidence)?;
            }
            EventData::Review {
                proposal,
                verifier,
                accepted,
                evidence,
                supersedes,
            } => {
                if !valid_name(verifier) || self.review_by_proposal.contains_key(proposal) {
                    return Err("invalid verifier or proposal already reviewed".into());
                }
                let (claim, proposed) = self.proposal(proposal)?;
                let proposed_spans = self.support_spans(proposed)?;
                let checked_spans = self.support_spans(evidence)?;
                if !checked_spans.iter().any(|span| {
                    proposed_spans
                        .iter()
                        .any(|original| span.source == original.source)
                }) {
                    return Err("review evidence does not cover the proposal's source".into());
                }
                if let Some(prior) = supersedes {
                    if !accepted || self.successor.contains_key(prior) {
                        return Err("correction requires an active accepted predecessor".into());
                    }
                    let (prior_claim, prior_evidence, prior_verifier) = self.accepted(prior)?;
                    let prior_spans = self.support_spans(prior_evidence)?;
                    let old_sources: BTreeSet<_> = prior_spans
                        .iter()
                        .map(|span| span.source.as_str())
                        .collect();
                    let new_sources: BTreeSet<_> = checked_spans
                        .iter()
                        .map(|span| span.source.as_str())
                        .collect();
                    let previous_end = prior_spans.iter().map(|span| span.end_ms).max();
                    let next_end = checked_spans.iter().map(|span| span.end_ms).max();
                    if prior_claim.binding() != claim.binding()
                        || prior_claim.effective_ms > claim.effective_ms
                        || old_sources != new_sources
                        || previous_end >= next_end
                        || prior_verifier != verifier
                    {
                        return Err(
                            "correction changes binding, authority, or evidence chronology".into(),
                        );
                    }
                }
                if *accepted {
                    if !self.scan_journal {
                        let binding = claim.binding();
                        self.by_binding
                            .entry(binding)
                            .or_default()
                            .push(event.id.clone());
                    }
                    if let Some(prior) = supersedes {
                        self.successor.insert(prior.clone(), event.id.clone());
                    }
                }
                self.review_by_proposal
                    .insert(proposal.clone(), event.id.clone());
            }
        }

        self.last_observed_ms = Some(event.observed_ms);
        self.events.insert(event.id.clone(), event);
        Ok(Admission::Appended)
    }

    fn proposal(&self, id: &str) -> Outcome<(&Claim, &[String])> {
        match self.events.get(id).map(|event| &event.data) {
            Some(EventData::Propose { claim, evidence }) => Ok((claim, evidence)),
            _ => Err("review does not reference a prior proposal".into()),
        }
    }

    fn accepted(&self, id: &str) -> Outcome<(&Claim, &[String], &str)> {
        match self.events.get(id).map(|event| &event.data) {
            Some(EventData::Review {
                proposal,
                accepted: true,
                evidence,
                verifier,
                ..
            }) => Ok((self.proposal(proposal)?.0, evidence, verifier)),
            _ => Err("expected a prior accepted review".into()),
        }
    }

    fn support_spans<'a>(&'a self, ids: &[String]) -> Outcome<Vec<&'a Span>> {
        if ids.is_empty() || ids.len() > MAX_REFERENCES {
            return Err("invalid evidence count".into());
        }
        let mut seen = BTreeSet::new();
        ids.iter()
            .map(|id| {
                if !seen.insert(id) {
                    return Err("duplicate evidence reference".into());
                }
                match self.events.get(id).map(|event| &event.data) {
                    Some(EventData::Observe { span, .. }) => Ok(span),
                    _ => Err("evidence must reference a prior observation".into()),
                }
            })
            .collect()
    }

    /// Stable readback for independent replay. The durable host replays the original ordered log.
    pub fn snapshot(&self) -> Value {
        let bindings: Vec<_> = self.by_binding.iter().collect();
        json!({
            "events": self.events,
            "last_observed_ms": self.last_observed_ms,
            "bindings": bindings,
            "review_by_proposal": self.review_by_proposal,
            "successor": self.successor,
        })
    }

    /// Evaluate already received history at an effective world time. Status and entire provenance
    /// also count against the byte budget. With too little room for the fallback itself, reject.
    pub fn view(&self, request: &Query) -> Outcome<View> {
        if !valid_name(&request.entity)
            || !valid_name(&request.predicate)
            || request.max_bytes > MAX_VIEW_BYTES
        {
            return Err("invalid view key or byte budget".into());
        }
        let fallback = View::empty(Decision::OutOfBudget);
        if view_len(&fallback)? > request.max_bytes {
            return Err("view budget cannot hold an explicit unavailable result".into());
        }
        let binding = (
            request.entity.clone(),
            request.predicate.clone(),
            request.scope,
        );
        let mut values = BTreeSet::new();
        let mut support = Vec::new();
        let checked: Vec<&String> = if self.scan_journal {
            self.events
                .iter()
                .filter_map(|(id, event)| {
                    matches!(event.data, EventData::Review { accepted: true, .. }).then_some(id)
                })
                .collect()
        } else {
            self.by_binding
                .get(&binding)
                .into_iter()
                .flatten()
                .collect()
        };
        for id in checked {
            let (claim, evidence, _) = self.accepted(id)?;
            if claim.entity != request.entity
                || claim.predicate != request.predicate
                || claim.scope != request.scope
            {
                continue;
            }
            if claim.effective_ms > request.at_ms
                || self.successor.get(id).is_some_and(|next| {
                    self.accepted(next)
                        .is_ok_and(|(successor, _, _)| successor.effective_ms <= request.at_ms)
                })
            {
                continue;
            }
            let EventData::Review { proposal, .. } = &self.events[id].data else {
                unreachable!("only accepted reviews are indexed");
            };
            values.insert(claim.value.as_ref());
            support.push(Support {
                review: id.clone(),
                proposal: proposal.clone(),
                observations: evidence.to_vec(),
            });
        }
        let (status, value) = match values.len() {
            0 => (Decision::Unknown, None),
            1 => match values.pop_first().flatten() {
                Some(value) => (Decision::Known, Some(value.clone())),
                None => (Decision::Unknown, None),
            },
            _ => (Decision::Conflict, None),
        };
        support.sort_unstable_by(|left, right| left.review.cmp(&right.review));
        let result = View {
            status,
            value,
            support,
        };
        Ok(if view_len(&result)? <= request.max_bytes {
            result
        } else {
            fallback
        })
    }
}

fn view_len(value: &View) -> Outcome<usize> {
    serde_json::to_vec(value)
        .map(|encoded| encoded.len())
        .map_err(|error| error.to_string())
}
