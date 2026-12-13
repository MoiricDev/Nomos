use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const STATE_CAP: usize = 32 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Arm {
    FlatOff,
    FlatOn,
    StructuredOff,
    StructuredOn,
    Timestamp,
    GuardedTimestamp,
}

impl Arm {
    fn structured(self) -> bool {
        matches!(self, Self::StructuredOff | Self::StructuredOn)
    }

    fn checks_corrections(self) -> bool {
        matches!(
            self,
            Self::FlatOn | Self::StructuredOn | Self::GuardedTimestamp
        )
    }

    fn timestamp_policy(self) -> bool {
        matches!(self, Self::Timestamp | Self::GuardedTimestamp)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub id: String,
    pub observed: u64,
    pub effective: u64,
    pub source: String,
    pub entity: String,
    pub relation: String,
    pub object: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

impl Event {
    fn valid(&self) -> bool {
        [
            &self.id,
            &self.source,
            &self.entity,
            &self.relation,
            &self.object,
        ]
        .into_iter()
        .all(|value| !value.trim().is_empty())
    }

    fn corrects(&self, prior: &Self) -> bool {
        self.source == prior.source
            && self.entity == prior.entity
            && self.relation == prior.relation
            && self.observed > prior.observed
            && self.effective >= prior.effective
    }
}

type Slots = BTreeMap<String, BTreeMap<String, Vec<Event>>>;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "representation", content = "records", rename_all = "snake_case")]
enum Store {
    Flat(Vec<String>),
    Structured(Slots),
}

impl Store {
    fn empty(arm: Arm) -> Self {
        if arm.structured() {
            Self::Structured(BTreeMap::new())
        } else {
            Self::Flat(Vec::new())
        }
    }

    fn all_events(&self) -> impl Iterator<Item = Event> + '_ {
        let (plain, structured) = match self {
            Self::Flat(records) => (Some(records.as_slice()), None),
            Self::Structured(slots) => (None, Some(slots)),
        };
        plain
            .into_iter()
            .flatten()
            .filter_map(|record| serde_json::from_str(record).ok())
            .chain(
                structured
                    .into_iter()
                    .flat_map(BTreeMap::values)
                    .flat_map(BTreeMap::values)
                    .flatten()
                    .cloned(),
            )
    }

    fn put(&mut self, event: Event) {
        match self {
            Self::Flat(records) => records.push(serde_json::to_string(&event).unwrap()),
            Self::Structured(slots) => slots
                .entry(event.entity.clone())
                .or_default()
                .entry(event.relation.clone())
                .or_default()
                .push(event),
        }
    }

    fn select(&self, entity: &str, relation: &str, at: u64) -> Option<Event> {
        let pick = |left: &Event, right: &Event| {
            (left.effective, left.observed, &left.id).cmp(&(
                right.effective,
                right.observed,
                &right.id,
            ))
        };
        match self {
            Self::Flat(_) => self
                .all_events()
                .filter(|e| e.entity == entity && e.relation == relation && e.effective <= at)
                .max_by(pick),
            Self::Structured(slots) => slots
                .get(entity)?
                .get(relation)?
                .iter()
                .filter(|e| e.effective <= at)
                .max_by(|left, right| pick(left, right))
                .cloned(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    version: u8,
    arm: Arm,
    store: Store,
}

impl State {
    pub fn new(arm: Arm) -> Self {
        Self {
            version: 1,
            arm,
            store: Store::empty(arm),
        }
    }

    pub fn observe(&mut self, event: Event) -> Result<&'static str, &'static str> {
        if !event.valid() {
            return Err("invalid_event");
        }
        if let Some(existing) = self
            .store
            .all_events()
            .find(|existing| existing.id == event.id)
        {
            return if existing == event {
                Ok("duplicate")
            } else {
                Err("conflicting_id")
            };
        }
        if self.arm.checks_corrections()
            && let Some(id) = &event.supersedes
            && !self
                .store
                .all_events()
                .any(|prior| &prior.id == id && event.corrects(&prior))
        {
            return Err("invalid_correction");
        }
        let mut proposed = self.clone();
        proposed.store.put(event);
        if serde_json::to_vec(&proposed).unwrap().len() > STATE_CAP {
            return Err("state_cap");
        }
        *self = proposed;
        Ok("applied")
    }

    pub fn restore(&mut self, state: State) -> Result<&'static str, &'static str> {
        if state.version != self.version || state.arm != self.arm {
            return Err("state_identity");
        }
        if serde_json::to_vec(&state).unwrap().len() > STATE_CAP {
            return Err("state_cap");
        }
        let mut reconstructed = State::new(self.arm);
        // Corrections remain in the same slot as their predecessors. Stored
        // per-slot order is therefore sufficient to revalidate correction chains.
        for event in state.store.all_events() {
            if reconstructed.observe(event)? != "applied" {
                return Err("duplicate_snapshot_event");
            }
        }
        if reconstructed != state {
            return Err("noncanonical_state");
        }
        *self = state;
        Ok("restored")
    }

    pub fn arm(&self) -> Arm {
        self.arm
    }

    pub fn selected(&self, entity: &str, relation: &str, at: u64) -> Option<Event> {
        if self.arm.timestamp_policy() {
            let mut eligible: Vec<_> = self.store.all_events().collect();
            eligible.sort_unstable_by(|left, right| {
                (right.effective, right.observed, &right.id).cmp(&(
                    left.effective,
                    left.observed,
                    &left.id,
                ))
            });
            eligible.into_iter().find(|event| {
                event.entity == entity && event.relation == relation && event.effective <= at
            })
        } else {
            self.store.select(entity, relation, at)
        }
    }

    pub fn events_for(&self, entity: &str, relation_prefix: &str, at: u64) -> Vec<Event> {
        let relations: std::collections::BTreeSet<_> = self
            .store
            .all_events()
            .filter(|event| event.entity == entity && event.relation.starts_with(relation_prefix))
            .map(|event| event.relation)
            .collect();
        relations
            .iter()
            .filter_map(|relation| self.selected(entity, relation, at))
            .collect()
    }

    pub fn query(&self, query: Query, action: Option<ActionSpec>) -> Value {
        let Some(primary) = self.selected(&query.entity, &query.relation, query.at) else {
            return json!({"status":"ok", "value":null, "evidence_ids":[], "action":null});
        };
        let mut evidence = vec![primary.id];
        let mut proposal = None;
        if let Some(action) = action
            && !action.verb.trim().is_empty()
        {
            let target = action.noun.unwrap_or(query.entity);
            let mut proposed = json!({
                "verb": action.verb,
                "target": target,
                "argument": primary.object,
            });
            if let Some(relation) = action.relation {
                if let Some(secondary) = self.selected(&primary.object, &relation, query.at) {
                    evidence.push(secondary.id);
                    proposed["secondary"] = json!(secondary.object);
                    proposal = Some(proposed);
                }
            } else {
                proposal = Some(proposed);
            }
        }
        json!({"status":"ok", "value":primary.object, "evidence_ids":evidence, "action":proposal})
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub entity: String,
    pub relation: String,
    pub at: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionSpec {
    pub verb: String,
    pub noun: Option<String>,
    pub relation: Option<String>,
}
