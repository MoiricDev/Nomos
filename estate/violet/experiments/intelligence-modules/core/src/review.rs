//! Agreement on Rust operators and PrOntoQA Boolean answers.
//!
//! A null PrOntoQA answer defers the case. Rust replies must name one of the
//! case's two operators. Numeric review requires a defined exact equivalence.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Catalog, Outcome, Reply, Request, finish};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RustOperator {
    #[serde(rename = "+")]
    Add,
    #[serde(rename = "-")]
    Subtract,
    #[serde(rename = "==")]
    Equal,
    #[serde(rename = "!=")]
    NotEqual,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Choice {
    Boolean(bool),
    Operator(RustOperator),
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ReviewOutcome {
    Accept {
        decision: Choice,
    },
    Defer {
        proposer: Option<Choice>,
        reviewer: Option<Choice>,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Review {
    pub id: String,
    #[serde(flatten)]
    pub outcome: ReviewOutcome,
}

enum ChoicePort {
    Boolean,
    RustOperator,
}

impl ChoicePort {
    fn choice(&self, module: &str, request: &Request, reply: Reply) -> Outcome<Option<Choice>> {
        let invalid = || {
            format!(
                "{module} returned an invalid review decision for {}",
                request.id
            )
        };
        match self {
            Self::Boolean => match reply.prediction.get("answer") {
                Some(Value::Bool(answer)) => Ok(Some(Choice::Boolean(*answer))),
                Some(Value::Null) => Ok(None),
                _ => Err(invalid()),
            },
            Self::RustOperator => {
                let operator = reply.prediction.get("operator").ok_or_else(invalid)?;
                if !request
                    .case
                    .get("choices")
                    .and_then(Value::as_array)
                    .is_some_and(|choices| choices.contains(operator))
                {
                    return Err(format!(
                        "{module} returned operator {operator} outside the allowed choices for {}",
                        request.id
                    ));
                }
                serde_json::from_value(operator.clone())
                    .map(|operator| Some(Choice::Operator(operator)))
                    .map_err(|_| invalid())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CONTRACTS;
    use serde_json::json;

    const PROPOSER: &str = "qwen-coder-instruct";
    const REVIEWER: &str = "opendcoder-rust-operator";

    fn operator_case(id: &str, choices: [&str; 2]) -> Request {
        Request {
            id: id.into(),
            case: json!({"kind":"rust_operator_case","prefix":"a ","suffix":" b","choices":choices}),
        }
    }

    fn operator_reply(id: &str, operator: Option<&str>) -> Reply {
        Reply {
            id: id.into(),
            prediction: json!({"kind":"rust_operator_prediction","operator":operator}),
        }
    }

    #[test]
    fn joins_shuffled_batches_in_case_order_and_defers_disagreement() {
        let catalog = Catalog::from_json(CONTRACTS).unwrap();
        let arithmetic = ["+", "-"];
        let comparison = ["==", "!="];
        let rows = catalog
            .review(
                PROPOSER,
                REVIEWER,
                vec![
                    operator_case("add", arithmetic),
                    operator_case("compare", comparison),
                    operator_case("subtract", arithmetic),
                ],
                vec![
                    operator_reply("compare", Some("==")),
                    operator_reply("subtract", Some("-")),
                    operator_reply("add", Some("+")),
                ],
                vec![
                    operator_reply("subtract", Some("-")),
                    operator_reply("add", Some("+")),
                    operator_reply("compare", Some("!=")),
                ],
            )
            .unwrap();
        assert_eq!(
            serde_json::to_value(rows).unwrap(),
            json!([
                {"id":"add","status":"accept","decision":"+"},
                {"id":"compare","status":"defer","proposer":"==","reviewer":"!="},
                {"id":"subtract","status":"accept","decision":"-"}
            ])
        );
    }

    #[test]
    fn rejects_incompatible_unsupported_and_self_review_pairs() {
        let catalog = Catalog::from_json(CONTRACTS).unwrap();
        for (proposer, reviewer, expected) in [
            (PROPOSER, "opendcoder", "incompatible review ports"),
            (PROPOSER, PROPOSER, "distinct modules"),
            (
                "lewm-pusht",
                "lewm-pusht-persistence",
                "unsupported review ports",
            ),
            ("codi-gpt2", "gpt2-gsm8k", "unsupported review ports"),
            (PROPOSER, "unknown", "unknown module"),
        ] {
            let error = catalog
                .review(proposer, reviewer, vec![], vec![], vec![])
                .unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn rejects_cross_case_operators_and_stale_reply_ids() {
        let catalog = Catalog::from_json(CONTRACTS).unwrap();
        for (id, operation, expected) in [
            ("a", Some("=="), "outside the allowed choices for a"),
            ("stale", Some("+"), "missing a"),
            ("a", None, "rust_operator_prediction /operator"),
        ] {
            let error = catalog
                .review(
                    PROPOSER,
                    REVIEWER,
                    vec![operator_case("a", ["+", "-"])],
                    vec![operator_reply("a", Some("+"))],
                    vec![operator_reply(id, operation)],
                )
                .unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn checks_a_single_side_before_joining_ordered_choices() {
        let catalog = Catalog::from_json(CONTRACTS).unwrap();
        let cases = [operator_case("a", ["+", "-"])];
        let replies = || vec![operator_reply("a", Some("-"))];
        let left = catalog
            .review_choices(PROPOSER, REVIEWER, PROPOSER, &cases, replies())
            .unwrap();
        assert_eq!(left, vec![Some(Choice::Operator(RustOperator::Subtract))]);
        let wrong = catalog
            .review_choices(PROPOSER, REVIEWER, "opendcoder", &cases, replies())
            .unwrap_err();
        assert!(wrong.contains("not in the review pair"), "{wrong}");
        assert!(join_review_choices(&cases, left, vec![]).is_err());
    }

    #[test]
    fn boolean_false_is_a_decision_and_wrong_reply_schema_is_rejected() {
        let catalog = Catalog::from_json(CONTRACTS).unwrap();
        let case = Request {
            id: "b".into(),
            case: json!({"kind":"prontoqa_boolean","question":"Does this follow?"}),
        };
        let review = |kind: &str, answer: Value| {
            let left = Reply {
                id: "b".into(),
                prediction: json!({"kind":"boolean_answer","answer":false}),
            };
            let right = Reply {
                id: "b".into(),
                prediction: json!({"kind":kind,"answer":answer}),
            };
            catalog.review(
                "coconut-prontoqa",
                "gpt2-prontoqa",
                vec![case.clone()],
                vec![left],
                vec![right],
            )
        };
        assert_eq!(
            review("boolean_answer", json!(false)).unwrap()[0].outcome,
            ReviewOutcome::Accept {
                decision: Choice::Boolean(false)
            }
        );
        assert_eq!(
            review("boolean_answer", Value::Null).unwrap()[0].outcome,
            ReviewOutcome::Defer {
                proposer: Some(Choice::Boolean(false)),
                reviewer: None
            }
        );
        assert!(review("numeric_answer", json!(false)).is_err());
        assert!(review("boolean_answer", json!(0)).is_err());
    }
}

impl Catalog {
    fn review_port(&self, proposer: &str, reviewer: &str) -> Outcome<ChoicePort> {
        if proposer == reviewer {
            return Err("review requires two distinct modules".into());
        }
        let left_signature = self.signature(proposer)?;
        let right_signature = self.signature(reviewer)?;
        if left_signature.input != right_signature.input
            || left_signature.output != right_signature.output
        {
            return Err(format!(
                "incompatible review ports: {proposer} {} -> {}, {reviewer} {} -> {}",
                left_signature.input,
                left_signature.output,
                right_signature.input,
                right_signature.output
            ));
        }
        match (
            left_signature.input.as_str(),
            left_signature.output.as_str(),
        ) {
            ("prontoqa_boolean", "boolean_answer") => Ok(ChoicePort::Boolean),
            ("rust_operator_case", "rust_operator_prediction") => Ok(ChoicePort::RustOperator),
            (input, output) => Err(format!("unsupported review ports: {input} -> {output}")),
        }
    }

    /// Check that the two module signatures support categorical review before invoking either.
    pub fn check_review_pair(&self, proposer: &str, reviewer: &str) -> Outcome<()> {
        self.review_port(proposer, reviewer).map(|_| ())
    }

    /// Validate one module's replies and return its choices in source case order.
    pub fn review_choices(
        &self,
        proposer: &str,
        reviewer: &str,
        side_module: &str,
        requests: &[Request],
        replies: Vec<Reply>,
    ) -> Outcome<Vec<Option<Choice>>> {
        let port = self.review_port(proposer, reviewer)?;
        if side_module != proposer && side_module != reviewer {
            return Err(format!("{side_module} is not in the review pair"));
        }
        let replies = finish(self.batch(side_module, requests.to_vec())?, replies)?;
        requests
            .iter()
            .zip(replies)
            .map(|(case, reply)| port.choice(side_module, case, reply))
            .collect()
    }

    /// Validate both independent reply batches, then emit review decisions in case order.
    pub fn review(
        &self,
        proposer: &str,
        reviewer: &str,
        requests: Vec<Request>,
        left: Vec<Reply>,
        right: Vec<Reply>,
    ) -> Outcome<Vec<Review>> {
        let left = self.review_choices(proposer, reviewer, proposer, &requests, left)?;
        let right = self.review_choices(proposer, reviewer, reviewer, &requests, right)?;
        join_review_choices(&requests, left, right)
    }
}

/// Join the two ordered results from `review_choices` for the same request batch.
pub fn join_review_choices(
    requests: &[Request],
    proposer: Vec<Option<Choice>>,
    reviewer: Vec<Option<Choice>>,
) -> Outcome<Vec<Review>> {
    if proposer.len() != requests.len() || reviewer.len() != requests.len() {
        return Err("request and review choice counts differ".into());
    }
    Ok(requests
        .iter()
        .zip(proposer.into_iter().zip(reviewer))
        .map(|(case, (proposer, reviewer))| Review {
            id: case.id.clone(),
            outcome: match (proposer, reviewer) {
                (Some(left), Some(right)) if left == right => {
                    ReviewOutcome::Accept { decision: left }
                }
                (proposer, reviewer) => ReviewOutcome::Defer { proposer, reviewer },
            },
        })
        .collect())
}
