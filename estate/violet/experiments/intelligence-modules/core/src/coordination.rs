//! A pure state machine for independent categorical inference and optional candidate tests.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::review::{Choice, ReviewOutcome, join_review_choices};
use crate::{Catalog, Outcome, Reply, Request};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Proposer,
    Reviewer,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationPolicy {
    #[default]
    OnDisagreement,
    EveryCase,
}

#[derive(Debug, Serialize)]
#[serde(tag = "effect", rename_all = "snake_case")]
pub enum Effect {
    Infer {
        role: Role,
        module: String,
        cases: Vec<Request>,
    },
    Test {
        requests: Vec<EvidenceRequest>,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct EvidenceRequest {
    pub case: Request,
    /// Distinct, non-null model choices that the typed case permits.
    pub candidates: Vec<Choice>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "observation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Observation {
    Inference {
        role: Role,
        module: String,
        replies: Vec<Reply>,
    },
    /// The caller is responsible for authenticating the evaluator and obtaining actual test results.
    Evidence {
        evaluator: String,
        cases: Vec<CaseVerdicts>,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaseVerdicts {
    pub id: String,
    pub verdicts: Vec<CandidateVerdict>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateVerdict {
    pub candidate: Choice,
    pub passed: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DecisionOrigin {
    Agreement,
    SuppliedTest { evaluator: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenReason {
    AwaitingEvidence,
    NoEligibleCandidates,
    NoPassingCandidate,
    MultiplePassingCandidates,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ResolutionOutcome {
    Accepted {
        decision: Choice,
        origin: DecisionOrigin,
    },
    Open {
        proposer: Option<Choice>,
        reviewer: Option<Choice>,
        reason: OpenReason,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Resolution {
    pub id: String,
    #[serde(flatten)]
    pub outcome: ResolutionOutcome,
}

enum State {
    Inference {
        proposer: Option<Vec<Option<Choice>>>,
        reviewer: Option<Vec<Option<Choice>>>,
    },
    Evidence {
        requests: Vec<EvidenceRequest>,
        results: Vec<Resolution>,
    },
    Finished(Vec<Resolution>),
}

pub struct Coordinator<'a> {
    catalog: &'a Catalog,
    proposer: String,
    reviewer: String,
    cases: Vec<Request>,
    policy: VerificationPolicy,
    state: State,
}

impl<'a> Coordinator<'a> {
    /// Validate the roles and all cases before either inference batch becomes ready.
    pub fn new(
        catalog: &'a Catalog,
        proposer: &str,
        reviewer: &str,
        cases: Vec<Request>,
    ) -> Outcome<Self> {
        Self::with_policy(
            catalog,
            proposer,
            reviewer,
            cases,
            VerificationPolicy::default(),
        )
    }

    pub fn with_policy(
        catalog: &'a Catalog,
        proposer: &str,
        reviewer: &str,
        cases: Vec<Request>,
        policy: VerificationPolicy,
    ) -> Outcome<Self> {
        if cases.is_empty() {
            return Err("coordination requires at least one case".into());
        }
        catalog.check_review_pair(proposer, reviewer)?;
        catalog.batch(proposer, cases.clone())?;
        Ok(Self {
            catalog,
            proposer: proposer.into(),
            reviewer: reviewer.into(),
            cases,
            policy,
            state: State::Inference {
                proposer: None,
                reviewer: None,
            },
        })
    }

    /// List ready effects in role order. Reading them leaves the state unchanged.
    pub fn pending(&self) -> Vec<Effect> {
        match &self.state {
            State::Inference { proposer, reviewer } => [
                (Role::Proposer, &self.proposer, proposer),
                (Role::Reviewer, &self.reviewer, reviewer),
            ]
            .into_iter()
            .filter(|(_, _, result)| result.is_none())
            .map(|(role, module, _)| Effect::Infer {
                role,
                module: module.clone(),
                cases: self.cases.clone(),
            })
            .collect(),
            State::Evidence { requests, .. } => vec![Effect::Test {
                requests: requests.clone(),
            }],
            State::Finished(_) => Vec::new(),
        }
    }

    /// Results become available after both inference observations and stay visible during evidence.
    pub fn results(&self) -> Option<&[Resolution]> {
        match &self.state {
            State::Inference { .. } => None,
            State::Evidence { results, .. } | State::Finished(results) => Some(results),
        }
    }

    /// Apply one complete observation. A rejected observation leaves all pending effects intact.
    pub fn observe(&mut self, observation: Observation) -> Outcome<()> {
        match observation {
            Observation::Inference {
                role,
                module,
                replies,
            } => self.observe_inference(role, &module, replies),
            Observation::Evidence { evaluator, cases } => self.observe_evidence(evaluator, cases),
        }
    }

    fn observe_inference(&mut self, role: Role, module: &str, replies: Vec<Reply>) -> Outcome<()> {
        let State::Inference { proposer, reviewer } = &mut self.state else {
            return Err("no inference observations are pending".into());
        };
        let (expected, current, other) = match role {
            Role::Proposer => (&self.proposer, proposer, reviewer),
            Role::Reviewer => (&self.reviewer, reviewer, proposer),
        };
        if module != expected {
            return Err(format!(
                "expected module {expected} for {role:?}, got {module}"
            ));
        }
        if current.is_some() {
            return Err(format!("duplicate inference from {module}"));
        }
        let choices = self.catalog.review_choices(
            &self.proposer,
            &self.reviewer,
            module,
            &self.cases,
            replies,
        )?;
        let Some(other_choices) = other else {
            *current = Some(choices);
            return Ok(());
        };
        let (left, right) = match role {
            Role::Proposer => (choices, other_choices.clone()),
            Role::Reviewer => (other_choices.clone(), choices),
        };
        let reviews = join_review_choices(&self.cases, left, right)?;
        let mut requests = Vec::new();
        let mut results = Vec::with_capacity(self.cases.len());
        for (case, review) in self.cases.iter().zip(reviews) {
            let outcome = match review.outcome {
                ReviewOutcome::Accept { decision }
                    if self.policy == VerificationPolicy::OnDisagreement =>
                {
                    ResolutionOutcome::Accepted {
                        decision,
                        origin: DecisionOrigin::Agreement,
                    }
                }
                ReviewOutcome::Accept { decision } => {
                    defer(case, Some(decision.clone()), Some(decision), &mut requests)
                }
                ReviewOutcome::Defer { proposer, reviewer } => {
                    defer(case, proposer, reviewer, &mut requests)
                }
            };
            results.push(Resolution {
                id: review.id,
                outcome,
            });
        }
        self.state = if requests.is_empty() {
            State::Finished(results)
        } else {
            State::Evidence { requests, results }
        };
        Ok(())
    }

    fn observe_evidence(&mut self, evaluator: String, cases: Vec<CaseVerdicts>) -> Outcome<()> {
        let State::Evidence { requests, results } = &mut self.state else {
            return Err("no candidate evidence is pending".into());
        };
        let name = evaluator.trim();
        if name.is_empty() || name != evaluator || name == self.proposer || name == self.reviewer {
            return Err("evidence requires a distinct named evaluator".into());
        }
        if requests.len() != cases.len() {
            return Err("evidence case count differs from pending requests".into());
        }
        let mut by_id = BTreeMap::new();
        for case in cases {
            if by_id.insert(case.id, case.verdicts).is_some() {
                return Err("duplicate evidence case ID".into());
            }
        }
        let mut matching = BTreeMap::new();
        for expected in requests {
            let id = &expected.case.id;
            let verdicts = by_id
                .remove(id)
                .ok_or_else(|| format!("missing evidence for {id}"))?;
            let passing = passing_candidates(id, &expected.candidates, &verdicts)?;
            matching.insert(id, passing);
        }

        let mut results = std::mem::take(results);
        for row in &mut results {
            let Some(passing) = matching.remove(&row.id) else {
                continue;
            };
            let ResolutionOutcome::Open { reason, .. } = &mut row.outcome else {
                unreachable!("only open results request evidence");
            };
            match passing.as_slice() {
                [] if *reason == OpenReason::NoEligibleCandidates => {}
                [] => *reason = OpenReason::NoPassingCandidate,
                [choice] => {
                    row.outcome = ResolutionOutcome::Accepted {
                        decision: choice.clone(),
                        origin: DecisionOrigin::SuppliedTest {
                            evaluator: evaluator.clone(),
                        },
                    };
                }
                _ => *reason = OpenReason::MultiplePassingCandidates,
            }
        }
        self.state = State::Finished(results);
        Ok(())
    }
}

fn defer(
    case: &Request,
    proposer: Option<Choice>,
    reviewer: Option<Choice>,
    requests: &mut Vec<EvidenceRequest>,
) -> ResolutionOutcome {
    let mut candidates = Vec::new();
    for choice in [&proposer, &reviewer].into_iter().flatten() {
        if !candidates.contains(choice) {
            candidates.push(choice.clone());
        }
    }
    let reason = if candidates.is_empty() {
        OpenReason::NoEligibleCandidates
    } else {
        OpenReason::AwaitingEvidence
    };
    requests.push(EvidenceRequest {
        case: case.clone(),
        candidates,
    });
    ResolutionOutcome::Open {
        proposer,
        reviewer,
        reason,
    }
}

fn passing_candidates(
    id: &str,
    candidates: &[Choice],
    verdicts: &[CandidateVerdict],
) -> Outcome<Vec<Choice>> {
    if candidates.len() != verdicts.len() {
        return Err(format!(
            "{id}: evidence count differs from pending candidates"
        ));
    }
    let mut passing = Vec::new();
    for candidate in candidates {
        let mut matches = verdicts.iter().filter(|item| item.candidate == *candidate);
        let verdict = matches
            .next()
            .ok_or_else(|| format!("{id}: missing evidence for candidate {candidate:?}"))?;
        if matches.next().is_some() {
            return Err(format!(
                "{id}: duplicate evidence for candidate {candidate:?}"
            ));
        }
        if verdict.passed {
            passing.push(candidate.clone());
        }
    }
    Ok(passing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json, to_value};

    const PROPOSER: &str = "proposer";
    const REVIEWER: &str = "reviewer";
    const EVALUATOR: &str = "test-runner";

    fn catalog() -> Catalog {
        Catalog::from_json(
            r#"{
                "version":1,
                "ports":{
                    "prontoqa_boolean":{
                        "type":"object","properties":{"question":{"type":"string"}},
                        "required":["question"],"additionalProperties":false
                    },
                    "boolean_answer":{
                        "type":"object","properties":{"answer":{"type":["boolean","null"]}},
                        "required":["answer"],"additionalProperties":false
                    },
                    "opaque":{"type":"object"}
                },
                "modules":{
                    "proposer":{"input":"prontoqa_boolean","output":"boolean_answer"},
                    "reviewer":{"input":"prontoqa_boolean","output":"boolean_answer"},
                    "opaque-left":{"input":"opaque","output":"opaque"},
                    "opaque-right":{"input":"opaque","output":"opaque"}
                }
            }"#,
        )
        .unwrap()
    }

    fn case(id: &str) -> Request {
        Request {
            id: id.into(),
            case: json!({"kind":"prontoqa_boolean","question":id}),
        }
    }

    fn inference(role: Role, rows: &[(&str, Option<bool>)]) -> Observation {
        let module = match role {
            Role::Proposer => PROPOSER,
            Role::Reviewer => REVIEWER,
        };
        Observation::Inference {
            role,
            module: module.into(),
            replies: rows
                .iter()
                .map(|(id, answer)| Reply {
                    id: (*id).into(),
                    prediction: json!({"kind":"boolean_answer","answer":answer}),
                })
                .collect(),
        }
    }

    fn verdicts(id: &str, verdicts: &[(bool, bool)]) -> CaseVerdicts {
        CaseVerdicts {
            id: id.into(),
            verdicts: verdicts
                .iter()
                .map(|&(candidate, passed)| CandidateVerdict {
                    candidate: Choice::Boolean(candidate),
                    passed,
                })
                .collect(),
        }
    }

    fn evidence(cases: Vec<CaseVerdicts>) -> Observation {
        Observation::Evidence {
            evaluator: EVALUATOR.into(),
            cases,
        }
    }

    fn snapshot(coordinator: &Coordinator<'_>) -> Value {
        json!({"pending": coordinator.pending(), "results": coordinator.results()})
    }

    #[test]
    fn two_ready_batches_resolve_in_input_order_after_either_arrival_order() {
        let catalog = catalog();
        let cases = vec![case("agreement"), case("disagreement"), case("absent")];
        let mut results = Vec::new();
        for order in [
            [Role::Proposer, Role::Reviewer],
            [Role::Reviewer, Role::Proposer],
        ] {
            let mut coordinator =
                Coordinator::new(&catalog, PROPOSER, REVIEWER, cases.clone()).unwrap();
            let initial = coordinator.pending();
            assert!(matches!(
                initial.as_slice(),
                [
                    Effect::Infer {
                        role: Role::Proposer,
                        ..
                    },
                    Effect::Infer {
                        role: Role::Reviewer,
                        ..
                    }
                ]
            ));
            for effect in initial {
                let Effect::Infer {
                    cases: dispatched, ..
                } = effect
                else {
                    unreachable!()
                };
                assert_eq!(to_value(&cases).unwrap(), to_value(dispatched).unwrap());
            }
            for role in order {
                let disputed = role == Role::Proposer;
                coordinator
                    .observe(inference(
                        role,
                        &[
                            ("absent", None),
                            ("disagreement", Some(disputed)),
                            ("agreement", Some(false)),
                        ],
                    ))
                    .unwrap();
            }
            results.push(snapshot(&coordinator));
        }
        assert_eq!(results[0], results[1]);
        assert_eq!(
            results[0],
            json!({
                "pending":[{"effect":"test","requests":[
                    {"case":case("disagreement"),"candidates":[true,false]},
                    {"case":case("absent"),"candidates":[]}
                ]}],
                "results":[
                    {"id":"agreement","status":"accepted","decision":false,"origin":{"kind":"agreement"}},
                    {"id":"disagreement","status":"open","proposer":true,"reviewer":false,"reason":"awaiting_evidence"},
                    {"id":"absent","status":"open","proposer":null,"reviewer":null,"reason":"no_eligible_candidates"}
                ]
            })
        );
    }

    #[test]
    fn invalid_and_duplicate_model_observations_leave_pending_work_intact() {
        let catalog = catalog();
        let mut coordinator =
            Coordinator::new(&catalog, PROPOSER, REVIEWER, vec![case("a"), case("b")]).unwrap();
        let initial = snapshot(&coordinator);
        for invalid in [
            evidence(vec![]),
            inference(Role::Proposer, &[("a", Some(true))]),
            inference(Role::Proposer, &[("a", Some(true)), ("a", Some(false))]),
            inference(Role::Proposer, &[("a", Some(true)), ("foreign", None)]),
            Observation::Inference {
                role: Role::Proposer,
                module: REVIEWER.into(),
                replies: vec![],
            },
            Observation::Inference {
                role: Role::Proposer,
                module: PROPOSER.into(),
                replies: vec![
                    Reply {
                        id: "a".into(),
                        prediction: json!({"kind":"boolean_answer","answer":0}),
                    },
                    Reply {
                        id: "b".into(),
                        prediction: json!({"kind":"boolean_answer","answer":false}),
                    },
                ],
            },
        ] {
            assert!(coordinator.observe(invalid).is_err());
            assert_eq!(snapshot(&coordinator), initial);
        }
        let agreed = [("b", Some(false)), ("a", Some(true))];
        coordinator
            .observe(inference(Role::Reviewer, &agreed))
            .unwrap();
        let awaiting = snapshot(&coordinator);
        assert!(
            coordinator
                .observe(inference(Role::Reviewer, &agreed))
                .is_err()
        );
        assert_eq!(snapshot(&coordinator), awaiting);
        coordinator
            .observe(inference(Role::Proposer, &agreed))
            .unwrap();
        assert!(coordinator.pending().is_empty());
        assert_eq!(coordinator.results().unwrap()[0].id, "a");
    }

    #[test]
    fn accepts_complete_evidence_once_and_preserves_unresolved_results() {
        let catalog = catalog();
        let mut coordinator = Coordinator::new(
            &catalog,
            PROPOSER,
            REVIEWER,
            vec![
                case("unique"),
                case("none"),
                case("multiple"),
                case("absent"),
            ],
        )
        .unwrap();
        coordinator
            .observe(inference(
                Role::Proposer,
                &[
                    ("unique", None),
                    ("none", Some(true)),
                    ("multiple", Some(true)),
                    ("absent", None),
                ],
            ))
            .unwrap();
        coordinator
            .observe(inference(
                Role::Reviewer,
                &[
                    ("unique", Some(false)),
                    ("none", Some(false)),
                    ("multiple", Some(false)),
                    ("absent", None),
                ],
            ))
            .unwrap();
        let complete = || {
            vec![
                verdicts("absent", &[]),
                verdicts("multiple", &[(false, true), (true, true)]),
                verdicts("none", &[(false, false), (true, false)]),
                verdicts("unique", &[(false, true)]),
            ]
        };
        let awaiting = snapshot(&coordinator);
        let malformed = |replacement| {
            let mut cases = complete();
            cases[3] = replacement;
            evidence(cases)
        };
        for invalid in [
            evidence(vec![]),
            evidence(vec![
                verdicts("unique", &[(false, true)]),
                verdicts("unique", &[]),
                verdicts("none", &[]),
                verdicts("absent", &[]),
            ]),
            malformed(verdicts("foreign", &[(false, true)])),
            malformed(verdicts("unique", &[])),
            malformed(verdicts("unique", &[(true, true)])),
            Observation::Evidence {
                evaluator: REVIEWER.into(),
                cases: complete(),
            },
        ] {
            assert!(coordinator.observe(invalid).is_err());
            assert_eq!(snapshot(&coordinator), awaiting);
        }
        let mut duplicate_candidate = complete();
        duplicate_candidate[1] = verdicts("multiple", &[(true, true), (true, false)]);
        assert!(coordinator.observe(evidence(duplicate_candidate)).is_err());
        assert_eq!(snapshot(&coordinator), awaiting);

        coordinator.observe(evidence(complete())).unwrap();
        assert_eq!(
            to_value(coordinator.results()).unwrap(),
            json!([
                {"id":"unique","status":"accepted","decision":false,"origin":{"kind":"supplied_test","evaluator":EVALUATOR}},
                {"id":"none","status":"open","proposer":true,"reviewer":false,"reason":"no_passing_candidate"},
                {"id":"multiple","status":"open","proposer":true,"reviewer":false,"reason":"multiple_passing_candidates"},
                {"id":"absent","status":"open","proposer":null,"reviewer":null,"reason":"no_eligible_candidates"}
            ])
        );
        let done = snapshot(&coordinator);
        assert!(coordinator.pending().is_empty());
        assert!(coordinator.observe(evidence(complete())).is_err());
        assert_eq!(snapshot(&coordinator), done);
    }

    #[test]
    fn verifying_every_case_keeps_joint_answers_open_until_tested() {
        let catalog = catalog();
        let mut coordinator = Coordinator::with_policy(
            &catalog,
            PROPOSER,
            REVIEWER,
            vec![case("joint-fail"), case("joint-pass")],
            VerificationPolicy::EveryCase,
        )
        .unwrap();
        let joint = [("joint-pass", Some(true)), ("joint-fail", Some(false))];
        for role in [Role::Proposer, Role::Reviewer] {
            coordinator.observe(inference(role, &joint)).unwrap();
        }
        let pending = coordinator.pending();
        let [Effect::Test { requests }] = pending.as_slice() else {
            panic!("expected test requests")
        };
        assert_eq!(
            requests
                .iter()
                .map(|row| row.candidates.len())
                .collect::<Vec<_>>(),
            vec![1, 1]
        );
        assert!(coordinator.results().unwrap().iter().all(|row| matches!(
            row.outcome,
            ResolutionOutcome::Open {
                reason: OpenReason::AwaitingEvidence,
                ..
            }
        )));

        coordinator
            .observe(evidence(vec![
                verdicts("joint-fail", &[(false, false)]),
                verdicts("joint-pass", &[(true, true)]),
            ]))
            .unwrap();
        assert_eq!(
            to_value(coordinator.results()).unwrap(),
            json!([
                {"id":"joint-fail","status":"open","proposer":false,"reviewer":false,"reason":"no_passing_candidate"},
                {"id":"joint-pass","status":"accepted","decision":true,"origin":{"kind":"supplied_test","evaluator":EVALUATOR}}
            ])
        );
    }

    #[test]
    fn rejects_invalid_topologies_or_cases_before_dispatch() {
        let catalog = catalog();
        for (left, right, cases) in [
            (PROPOSER, REVIEWER, vec![]),
            (PROPOSER, REVIEWER, vec![case("a"), case("a")]),
            (PROPOSER, REVIEWER, vec![case("")]),
            (
                PROPOSER,
                REVIEWER,
                vec![Request {
                    id: "bad".into(),
                    case: json!({"kind":"opaque"}),
                }],
            ),
            (PROPOSER, PROPOSER, vec![case("a")]),
            (PROPOSER, "foreign", vec![case("a")]),
            (PROPOSER, "opaque-left", vec![case("a")]),
            ("opaque-left", "opaque-right", vec![case("a")]),
        ] {
            assert!(Coordinator::new(&catalog, left, right, cases).is_err());
        }
    }
}
