use serde_json::{Value, json};
use violet_x29_statistics::{
    Evidence, Manifest, adjudicate,
    catalog::catalog,
    methods::{bootstrap, holm, sign},
};

fn result(plan: Value, evidence: Value) -> Result<Value, String> {
    let plan: Manifest = serde_json::from_value(plan).unwrap();
    let evidence: Evidence = serde_json::from_value(evidence).unwrap();
    serde_json::to_value(adjudicate(&plan, &evidence)?).map_err(|e| e.to_string())
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-10, "{a} versus {b}");
}
fn root(id: &str, c: &str, max: u64) -> Value {
    json!({"id":id,"cluster":c,"max":max})
}
fn row(id: &str, candidate: u64, control: u64) -> Value {
    json!({"id":id,"candidate":{"score":candidate},"control":{"score":control}})
}
fn submission(rows: Vec<Value>) -> Value {
    json!({"admitted":true,"evidence":"synthetic-test","rows":rows})
}

#[test]
fn sign_probabilities_and_clopper_pearson() {
    assert_eq!(sign(0, 0), (1.0, None));
    let (p, ci) = sign(6, 0);
    near(p, 1.0 / 64.0);
    near(ci.unwrap()[0], 0.025_f64.powf(1.0 / 6.0));
    near(ci.unwrap()[1], 1.0);
    let (p, ci) = sign(1, 1);
    near(p, 0.75);
    near(ci.unwrap()[0], 1.0 - 0.975_f64.sqrt());
    near(ci.unwrap()[1], 0.975_f64.sqrt());
    near(sign(0, 6).0, 1.0);
}
#[test]
fn bootstrap_and_holm_known_answers() {
    assert_eq!(holm(&[0.04, 0.01, 0.03]), [0.06, 0.03, 0.06]);
    assert_eq!(bootstrap(&[-1.0, 1.0]), [-1.0, 1.0]);
    assert_eq!(bootstrap(&[0.25]), [0.25, 0.25]);
    assert_eq!(
        bootstrap(&[-1.0, 0.4, 0.2, 0.8]),
        bootstrap(&[-1.0, 0.4, 0.2, 0.8])
    );
}
#[test]
fn cluster_weighting_and_native_progress() {
    let roster = vec![
        root("x", "a", 100),
        root("y", "a", 100),
        root("z", "b", 100),
    ];
    let rows = vec![row("x", 50, 0), row("y", 50, 0), row("z", 0, 100)];
    let report = result(
        json!({"cohorts":{"h3.scienceworld":roster}}),
        json!({"comparisons":{"h3.scienceworld.hosted":submission(rows)},"gates":{}}),
    )
    .unwrap();
    let c = &report["comparisons"]["h3.scienceworld.hosted"];
    let s = &c["paired_descriptives"];
    near(s["mean_difference"].as_f64().unwrap(), -0.25);
    assert_eq!(s["wins"], 1);
    assert_eq!(s["losses"], 1);
    assert_eq!(s["clusters"][0]["roots"], 2);
    assert_eq!(report["decisions"]["h3"]["family_p"], 1.0);
}
#[test]
fn structural_missing_and_candidate_failure_are_distinct() {
    let rows = vec![
        json!({"id":"x","candidate":"candidate_failure","control":{"score":1}}),
        json!({"id":"y","candidate":{"score":1},"control":"infrastructure_failure"}),
    ];
    let plan = json!({"cohorts":{"h2.rung2":[root("x","a",1),root("y","b",1),root("z","c",1)]}});
    let evidence = json!({"comparisons":{"h2.rung2.operator_off":submission(rows)},"gates":{}});
    let report = result(plan, evidence).unwrap();
    let c = &report["comparisons"]["h2.rung2.operator_off"];
    assert_eq!(c["registered_p"], 1.0);
    assert_eq!(c["available"], false);
    assert_eq!(c["submitted_pairs"], 2);
    assert_eq!(c["paired_graded_roots"], 1);
    assert_eq!(c["missing_root_ids"], json!(["z"]));
    assert_eq!(c["candidate_counts"]["candidate_failures"], 1);
    assert_eq!(c["control_counts"]["infrastructure_failures"], 1);
    assert_eq!(c["paired_descriptives"]["mean_difference"], -1.0);
    assert!(c["paired_descriptives"]["descriptive_sign_p"].is_null());
    assert!(c["paired_descriptives"]["conditional_win_interval_95"].is_null());
    assert!(c["paired_descriptives"]["mean_difference_bootstrap_95"].is_null());
    assert_eq!(report["decisions"]["h2"]["verdict"], "unavailable");
}
#[test]
fn full_supported_lane_preserves_missing_family_positions_and_admission() {
    let mut plan = json!({"cohorts":{}});
    let mut e = json!({"comparisons":{},"gates":{}});
    for (id, cohort) in catalog()
        .comparisons
        .into_iter()
        .filter(|(id, _)| id.starts_with("h2."))
    {
        let ids: Vec<_> = (0..10).map(|i| i.to_string()).collect();
        plan["cohorts"][cohort] = json!(ids.iter().map(|k| root(k, k, 1)).collect::<Vec<_>>());
        e["comparisons"][id] = submission(ids.iter().map(|k| row(k, 1, 0)).collect());
    }
    for gate in catalog()
        .gates
        .into_iter()
        .filter(|id| id.starts_with("h2."))
    {
        e["gates"][gate] = json!({"status":"pass","evidence":"fixture replay"});
    }
    let report = result(plan.clone(), e.clone()).unwrap();
    let lane = &report["decisions"]["h2"];
    assert_eq!(lane["verdict"], "supported");
    near(lane["holm_p"].as_f64().unwrap(), 3.0 / 1024.0);
    assert_eq!(report["decisions"]["h3"]["verdict"], "unavailable");
    e["gates"]["h2.operator_restore"]["status"] = json!("fail");
    assert_eq!(
        result(plan.clone(), e.clone()).unwrap()["decisions"]["h2"]["verdict"],
        "failed_control"
    );
    e["gates"]["h2.operator_restore"]["status"] = json!("pass");
    e["comparisons"]["h2.rung3.operator_off"]["admitted"] = json!(false);
    let r = result(plan, e).unwrap();
    assert_eq!(r["decisions"]["h2"]["family_p"], 1.0);
}
#[test]
fn exact_tie_and_five_point_boundary() {
    let plan =
        json!({"cohorts":{"h3.scienceworld_correction":[root("one","c",10),root("two","c",100)]}});
    let e = |rows| json!({"comparisons":{"h3.scienceworld_correction.flat_on":submission(rows)},"gates":{}});
    let tie = result(plan.clone(), e(vec![row("one", 1, 0), row("two", 0, 10)])).unwrap();
    let s = &tie["comparisons"]["h3.scienceworld_correction.flat_on"]["paired_descriptives"];
    assert_eq!(s["ties"], 1);
    assert!(s["conditional_win_interval_95"].is_null());
    let threshold = result(plan, e(vec![row("one", 1, 0), row("two", 0, 0)])).unwrap();
    assert_eq!(
        threshold["comparisons"]["h3.scienceworld_correction.flat_on"]["paired_descriptives"]["practical_threshold_met"],
        true
    );
}
#[test]
fn rejects_duplicate_roots_rows_unknown_scores_and_invalid_scale() {
    let p = |r: Vec<Value>| json!({"cohorts":{"h2.rung2":r}});
    let e = |r| json!({"comparisons":{"h2.rung2.operator_off":submission(r)},"gates":{}});
    assert!(result(p(vec![root("x", "c", 1), root("x", "d", 1)]), e(vec![])).is_err());
    assert!(
        result(
            p(vec![root("x", "c", 1)]),
            e(vec![row("x", 1, 0), row("x", 1, 0)])
        )
        .is_err()
    );
    assert!(result(p(vec![root("x", "c", 1)]), e(vec![row("y", 1, 0)])).is_err());
    assert!(result(p(vec![root("x", "c", 1)]), e(vec![row("x", 2, 0)])).is_err());
    assert!(result(p(vec![root("x", "c", 100)]), e(vec![])).is_err());
    assert!(
        serde_json::from_str::<Manifest>(r#"{"cohorts":{"h2.rung3":[],"h2.rung3":[]}}"#).is_err()
    );
}

#[test]
fn certified_scienceworld_sentinel_is_scoped_to_the_native_endpoint() {
    let evaluate = |cohort: &str, id: &str, max: u64, raw: i16| {
        let mut manifest = json!({"cohorts":{}});
        manifest["cohorts"][cohort] = json!([root("episode", "task", max)]);
        let mut grades = json!({"comparisons":{},"gates":{}});
        grades["comparisons"][id] = submission(vec![
            json!({"id":"episode","candidate":{"scienceworld_terminal_failure":raw},"control":{"score":0}}),
        ]);
        result(manifest, grades)
    };
    let id = "h3.scienceworld.hosted";
    let r = evaluate("h3.scienceworld", id, 100, -100).unwrap();
    assert_eq!(
        r["comparisons"][id]["candidate_counts"]["scienceworld_terminal_failures"],
        1
    );
    assert_eq!(r["comparisons"][id]["paired_descriptives"]["ties"], 1);
    assert!(evaluate("h3.scienceworld", id, 100, -1).is_err());
    assert!(evaluate("h3.scienceworld", id, 10, -100).is_err());
    assert!(evaluate("h2.rung2", "h2.rung2.operator_off", 1, -100).is_err());
}
