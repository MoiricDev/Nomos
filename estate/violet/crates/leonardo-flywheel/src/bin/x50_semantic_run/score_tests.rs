use serde_json::json;

use super::*;
use crate::schema::{Failure, Turn};

#[test]
fn wrong_but_identical_decisions_are_invariance_without_correctness() {
    let expected = [Decision::Clarify, Decision::Clarify, Decision::Escalate];
    let observed = Decision::Escalate;
    let mut stats = Pairs::default();
    stats.add([Some(&observed); 3], expected.each_ref());
    assert_eq!(stats.comparable_paraphrase_pairs, 1);
    assert_eq!(stats.invariant_pairs, 1);
    assert_eq!(stats.correct_paraphrase_pairs, 0);
    assert_eq!(stats.comparable_changed_pairs, 1);
    assert_eq!(stats.sensitive_pairs, 0);
    assert_eq!(stats.correct_triplets, 0);
}

#[test]
fn rendering_failure_preserves_only_the_failed_final_turns_plan() {
    let mut episode = Episode {
        key: WorkKey {
            depth: 8,
            id: "example".into(),
            kind: Kind::Original,
        },
        run_sha256: "digest".into(),
        turns: vec![Turn {
            elapsed_ms: 1,
            response: json!({"trace":{"decision":{"route":"direct","value":"bronze"},"fidelity":"render_failed"}}),
        }],
        failure: Some(Failure {
            stage: FailureStage::RenderingFailure,
            revision: 1,
            detail: "injected render error".into(),
        }),
    };
    let expected = Decision::Direct {
        value: Some("bronze".into()),
    };
    let final_turn = evaluate(&episode, &expected, 1, true);
    assert_eq!(final_turn.plan.as_ref(), Some(&expected));
    assert_eq!(final_turn.rendered, None);
    assert_eq!(final_turn.attribution, Attribution::RenderingFailure);
    assert_eq!(evaluate(&episode, &expected, 2, true).plan, None);
    episode.failure = None;
    episode.turns[0].response["trace"]["fidelity"] = "direct_fallback".into();
    let fallback = evaluate(&episode, &expected, 1, true);
    assert_eq!(fallback.plan.as_ref(), Some(&expected));
    assert_eq!(fallback.rendered, None);
    assert_eq!(fallback.attribution, Attribution::RendererFallback);
}

#[test]
fn exact_direct_value_requires_a_typed_value_or_the_rendered_answer() {
    let trace = json!({"decision":{"route":"direct"}});
    let expected = Decision::Direct {
        value: Some("copper".into()),
    };
    assert_eq!(project(&trace, true, None), None);
    assert_eq!(project(&trace, true, Some(" copper\n")), Some(expected));
    assert_eq!(
        project(&trace, false, Some("other")),
        Some(Decision::Direct { value: None })
    );
}

#[test]
fn nested_verifier_outcome_has_the_same_meaning_as_the_key() {
    let trace = json!({"decision":{"route":"verify","outcome":{
        "kind":"h46a","verdict":"unsat","equivalent_to_spec":true
    }}});
    let key: Decision = serde_json::from_value(json!({
        "route":"verify","verifier":"h46a","verdict":"unsat","equivalent_to_spec":true
    }))
    .unwrap();
    assert_eq!(project(&trace, false, None), Some(key));
}
