//! Case orchestration. The shell persists events and authenticates effect producers.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::Outcome;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Workflow {
    Video,
    Rust,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Propose,
    Verify,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    pub id: String,
    pub case_id: String,
    pub role: Role,
    pub module: String,
    pub input_sha256: String,
    pub attempt: u8,
    pub planned_seq: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Delivered,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Completion {
    pub status: Delivery,
    pub output_sha256: Option<String>,
    #[serde(default)]
    pub verdict: Option<Verdict>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub id: String,
    pub data: EventData,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventData {
    Admit {
        case_id: String,
        workflow: Workflow,
        input_sha256: String,
        proposers: Vec<String>,
        verifier: String,
        #[serde(default)]
        dependencies: Vec<String>,
        #[serde(default)]
        supersedes: Option<String>,
    },
    Started {
        effect: Effect,
    },
    Completed {
        effect: Effect,
        completion: Completion,
        receipt_sha256: String,
    },
    Interrupted {
        effect: Effect,
        reason: String,
    },
    Invalidate {
        object_sha256: String,
        reason: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Admission {
    Appended,
    Duplicate,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Work {
    Ready {
        effect: Effect,
    },
    Running {
        effect: Effect,
    },
    Done {
        effect: Effect,
        completion: Completion,
        receipt_sha256: Option<String>,
    },
}

impl Work {
    fn effect(&self) -> &Effect {
        match self {
            Self::Ready { effect } | Self::Running { effect } | Self::Done { effect, .. } => effect,
        }
    }

    fn completion(&self) -> Option<&Completion> {
        match self {
            Self::Done { completion, .. } => Some(completion),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
struct Slot {
    propose: Work,
    verify: Option<Work>,
}

#[derive(Clone, Debug, Serialize)]
struct Case {
    workflow: Workflow,
    input_sha256: String,
    dependencies: Vec<String>,
    verifier: String,
    supersedes: Option<String>,
    slots: Vec<Slot>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Resolution<'a> {
    Proposing,
    Verifying,
    Accepted {
        proposal_sha256: &'a str,
        verification_sha256: &'a str,
    },
    Rejected,
    Conflict,
    Unresolved,
    EvidenceInvalidated,
    Superseded {
        by: &'a str,
    },
}

#[derive(Serialize)]
struct CaseView<'a> {
    #[serde(flatten)]
    case: &'a Case,
    resolution: Resolution<'a>,
}

#[derive(Serialize)]
pub struct Snapshot<'a> {
    pub seq: u64,
    pub pending: Vec<&'a Effect>,
    pub running: Vec<&'a Effect>,
    cases: BTreeMap<&'a str, CaseView<'a>>,
    invalidated: &'a BTreeMap<String, String>,
}

#[derive(Default)]
pub struct Lifecycle {
    events: BTreeMap<String, EventData>,
    cases: BTreeMap<String, Case>,
    invalidated: BTreeMap<String, String>,
    superseded: BTreeMap<String, String>,
    seq: u64,
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn module(value: &str) -> bool {
    identifier(value.strip_prefix("hosted:").unwrap_or(value))
}

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn reason(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 1024 && !value.chars().any(char::is_control)
}

impl Effect {
    fn new(case_id: &str, role: Role, slot: usize, module: &str, input: &str, seq: u64) -> Self {
        let step = match role {
            Role::Propose => "propose",
            Role::Verify => "verify",
        };
        Self {
            id: format!("{case_id}:{step}:{slot}:1"),
            case_id: case_id.into(),
            role,
            module: module.into(),
            input_sha256: input.into(),
            attempt: 1,
            planned_seq: seq,
        }
    }

    fn retry(&self, seq: u64) -> Self {
        let mut next = self.clone();
        next.id.truncate(next.id.len() - 1);
        next.id.push('2');
        next.attempt = 2;
        next.planned_seq = seq;
        next
    }
}

impl Completion {
    fn validate(&self, role: Role) -> Outcome<()> {
        let has_object = self.output_sha256.as_deref().is_some_and(digest);
        let valid_status = match (role, self.status, self.verdict) {
            (Role::Propose, Delivery::Delivered, None) => has_object,
            (Role::Verify, Delivery::Delivered, Some(_)) => has_object,
            (Role::Propose, Delivery::Unavailable, None)
            | (Role::Verify, Delivery::Unavailable, Some(Verdict::Unknown)) => {
                self.output_sha256.is_none() && self.reason.is_some()
            }
            _ => false,
        };
        if !valid_status || !self.reason.as_deref().is_none_or(reason) {
            return Err("completion payload disagrees with effect role or delivery status".into());
        }
        Ok(())
    }
}

impl Slot {
    fn work(&self) -> impl Iterator<Item = &Work> {
        std::iter::once(&self.propose).chain(&self.verify)
    }
}

impl Case {
    fn data_objects(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.input_sha256.as_str())
            .chain(self.dependencies.iter().map(String::as_str))
    }

    fn resolution(&self) -> Resolution<'_> {
        if self
            .slots
            .iter()
            .any(|slot| slot.propose.completion().is_none())
        {
            return Resolution::Proposing;
        }
        if self.slots.iter().any(|slot| {
            slot.verify
                .as_ref()
                .is_some_and(|work| work.completion().is_none())
        }) {
            return Resolution::Verifying;
        }
        let mut failures = 0;
        let mut accepted = None;
        for slot in &self.slots {
            let Some(result) = slot.verify.as_ref().and_then(Work::completion) else {
                continue;
            };
            match result.verdict {
                Some(Verdict::Pass) => {
                    let proposal = slot
                        .propose
                        .completion()
                        .unwrap()
                        .output_sha256
                        .as_deref()
                        .unwrap();
                    let verification = result.output_sha256.as_deref().unwrap();
                    if self.workflow == Workflow::Rust {
                        return Resolution::Accepted {
                            proposal_sha256: proposal,
                            verification_sha256: verification,
                        };
                    }
                    if accepted.is_some_and(|(previous, _)| previous != proposal) {
                        return Resolution::Conflict;
                    }
                    accepted.get_or_insert((proposal, verification));
                }
                Some(Verdict::Fail) => failures += 1,
                _ => (),
            }
        }
        if let Some((proposal_sha256, verification_sha256)) = accepted {
            return Resolution::Accepted {
                proposal_sha256,
                verification_sha256,
            };
        }
        if failures == self.slots.len() {
            Resolution::Rejected
        } else {
            Resolution::Unresolved
        }
    }
}

impl Lifecycle {
    fn blocked(&self, id: &str, case: &Case) -> bool {
        self.superseded.contains_key(id)
            || case
                .data_objects()
                .any(|sha| self.invalidated.contains_key(sha))
            || case
                .slots
                .iter()
                .flat_map(Slot::work)
                .filter_map(Work::completion)
                .filter_map(|completion| completion.output_sha256.as_deref())
                .any(|sha| self.invalidated.contains_key(sha))
    }

    fn lookup(&self, effect: &Effect) -> Outcome<(usize, &Work)> {
        let case = self
            .cases
            .get(&effect.case_id)
            .ok_or("unknown effect case")?;
        case.slots
            .iter()
            .enumerate()
            .find_map(|(index, slot)| {
                slot.work()
                    .find(|work| work.effect() == effect)
                    .map(|work| (index, work))
            })
            .ok_or_else(|| "effect envelope does not match a current request".into())
    }

    fn work_mut(&mut self, effect: &Effect, index: usize) -> &mut Work {
        let slot = &mut self.cases.get_mut(&effect.case_id).unwrap().slots[index];
        match effect.role {
            Role::Propose => &mut slot.propose,
            Role::Verify => slot.verify.as_mut().unwrap(),
        }
    }

    pub fn apply(&mut self, event: Event) -> Outcome<Admission> {
        if !identifier(&event.id) {
            return Err("invalid event ID".into());
        }
        if let Some(existing) = self.events.get(&event.id) {
            return if *existing == event.data {
                Ok(Admission::Duplicate)
            } else {
                Err("conflicting event ID".into())
            };
        }
        let seq = self.seq.checked_add(1).ok_or("sequence overflow")?;
        match &event.data {
            EventData::Admit {
                case_id,
                workflow,
                input_sha256,
                proposers,
                verifier,
                dependencies,
                supersedes,
            } => {
                let unique: BTreeSet<_> = proposers.iter().collect();
                let sources: BTreeSet<_> = dependencies.iter().collect();
                if !identifier(case_id)
                    || self.cases.contains_key(case_id)
                    || !digest(input_sha256)
                    || !identifier(verifier)
                    || proposers.is_empty()
                    || proposers.len() > 8
                    || proposers.iter().any(|p| !module(p) || p == verifier)
                    || proposers.len() != unique.len()
                    || dependencies.len() > 64
                    || sources.len() != dependencies.len()
                    || dependencies
                        .iter()
                        .any(|sha| !digest(sha) || sha == input_sha256)
                    || dependencies
                        .iter()
                        .chain([input_sha256])
                        .any(|sha| self.invalidated.contains_key(sha))
                {
                    return Err("invalid or already admitted case".into());
                }
                if let Some(previous) = supersedes {
                    let prior = self.cases.get(previous).ok_or("unknown superseded case")?;
                    if prior.workflow != *workflow
                        || self.superseded.contains_key(previous)
                        || prior
                            .slots
                            .iter()
                            .flat_map(Slot::work)
                            .any(|work| matches!(work, Work::Running { .. }))
                    {
                        return Err("cannot supersede this case".into());
                    }
                    self.superseded.insert(previous.clone(), case_id.clone());
                }
                let slots = proposers
                    .iter()
                    .enumerate()
                    .map(|(index, name)| Slot {
                        propose: Work::Ready {
                            effect: Effect::new(
                                case_id,
                                Role::Propose,
                                index,
                                name,
                                input_sha256,
                                seq,
                            ),
                        },
                        verify: None,
                    })
                    .collect();
                self.cases.insert(
                    case_id.clone(),
                    Case {
                        workflow: *workflow,
                        input_sha256: input_sha256.clone(),
                        dependencies: dependencies.clone(),
                        verifier: verifier.clone(),
                        supersedes: supersedes.clone(),
                        slots,
                    },
                );
            }
            EventData::Started { effect } => {
                let (index, work) = self.lookup(effect)?;
                if !matches!(work, Work::Ready { .. })
                    || self.blocked(&effect.case_id, &self.cases[&effect.case_id])
                {
                    return Err("effect is not ready".into());
                }
                *self.work_mut(effect, index) = Work::Running {
                    effect: effect.clone(),
                };
            }
            EventData::Completed {
                effect,
                completion,
                receipt_sha256,
            } => {
                let (index, work) = self.lookup(effect)?;
                if !matches!(work, Work::Running { .. }) || !digest(receipt_sha256) {
                    return Err("completion requires a running effect and a receipt digest".into());
                }
                completion.validate(effect.role)?;
                let blocked = self.blocked(&effect.case_id, &self.cases[&effect.case_id]);
                *self.work_mut(effect, index) = Work::Done {
                    effect: effect.clone(),
                    completion: completion.clone(),
                    receipt_sha256: Some(receipt_sha256.clone()),
                };
                if let (Role::Propose, Some(output)) = (effect.role, &completion.output_sha256)
                    && !blocked
                    && !self.invalidated.contains_key(output)
                {
                    let case = self.cases.get_mut(&effect.case_id).unwrap();
                    let verify = Effect::new(
                        &effect.case_id,
                        Role::Verify,
                        index,
                        &case.verifier,
                        output,
                        seq,
                    );
                    case.slots[index].verify = Some(Work::Ready { effect: verify });
                }
            }
            EventData::Interrupted {
                effect,
                reason: why,
            } => {
                let (index, work) = self.lookup(effect)?;
                if !matches!(work, Work::Running { .. }) || !reason(why) {
                    return Err("invalid interruption".into());
                }
                let blocked = self.blocked(&effect.case_id, &self.cases[&effect.case_id]);
                let work =
                    if effect.attempt == 1 && !effect.module.starts_with("hosted:") && !blocked {
                        Work::Ready {
                            effect: effect.retry(seq),
                        }
                    } else {
                        Work::Done {
                            effect: effect.clone(),
                            receipt_sha256: None,
                            completion: Completion {
                                status: Delivery::Unavailable,
                                output_sha256: None,
                                verdict: (effect.role == Role::Verify).then_some(Verdict::Unknown),
                                reason: Some(why.clone()),
                            },
                        }
                    };
                *self.work_mut(effect, index) = work;
            }
            EventData::Invalidate {
                object_sha256,
                reason: why,
            } => {
                if !digest(object_sha256)
                    || !reason(why)
                    || self.invalidated.contains_key(object_sha256)
                {
                    return Err("invalid or repeated evidence invalidation".into());
                }
                self.invalidated.insert(object_sha256.clone(), why.clone());
            }
        }
        self.events.insert(event.id, event.data);
        self.seq = seq;
        Ok(Admission::Appended)
    }

    pub fn snapshot(&self) -> Snapshot<'_> {
        let mut snapshot = Snapshot {
            seq: self.seq,
            pending: Vec::new(),
            running: Vec::new(),
            cases: BTreeMap::new(),
            invalidated: &self.invalidated,
        };
        for (id, case) in &self.cases {
            let blocked = self.blocked(id, case);
            for work in case.slots.iter().flat_map(Slot::work) {
                match work {
                    Work::Ready { effect } if !blocked => snapshot.pending.push(effect),
                    Work::Running { effect } => snapshot.running.push(effect),
                    _ => (),
                }
            }
            let resolution = if let Some(successor) = self.superseded.get(id) {
                Resolution::Superseded { by: successor }
            } else if blocked {
                Resolution::EvidenceInvalidated
            } else {
                case.resolution()
            };
            snapshot.cases.insert(id, CaseView { case, resolution });
        }
        snapshot
    }
}
