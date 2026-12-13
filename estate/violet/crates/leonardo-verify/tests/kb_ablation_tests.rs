use std::collections::{BTreeMap, BTreeSet};

use leonardo_verify::kb_ablation::{
    EdgeSpec, FoundationKind, SupportGroupSpec, ablate_premise_set, classify_foundation,
    compute_kb_closure,
};

fn grp(id: &str, rec: &str, premises: &[&str]) -> SupportGroupSpec {
    SupportGroupSpec {
        group_id: id.into(),
        record_id: rec.into(),
        rationale: "test".into(),
        premises: premises.iter().map(|s| (*s).to_string()).collect(),
    }
}

#[test]
fn closes_arbitrary_depth_alternative_barriers_and_edges() {
    let mut groups = vec![grp("G-ROOT", "N0", &["SEED"])];
    for i in 1..=12 {
        let prev = format!("N{}", i - 1);
        let cur = format!("N{i}");
        groups.push(grp(&format!("GA-{i}"), &cur, &[&prev, "LEFT"]));
        groups.push(grp(&format!("GB-{i}"), &cur, &[&prev, "RIGHT"]));
    }
    let edges = vec![EdgeSpec {
        edge_id: "E-N12".into(),
        source: "N12".into(),
        target: "LEFT".into(),
    }];
    let revoked = BTreeSet::from(["SEED".to_string()]);
    let closed = compute_kb_closure(&revoked, &groups, &edges, &BTreeSet::new());
    assert!(closed.contains("N12"));
    assert!(closed.contains("E-N12"));
    assert!(!closed.contains("LEFT"));
}

#[test]
fn distinguishes_zero_group_empty_group_and_curated_unsupported() {
    let groups = vec![grp("G-EXPLICIT", "FOUND-EMPTY", &[])];
    let curated = BTreeSet::from(["DERIVED-UNSUP".to_string()]);
    assert_eq!(
        classify_foundation("BARE-ZERO", &groups, &curated),
        FoundationKind::ImplicitZeroGroup
    );
    assert_eq!(
        classify_foundation("FOUND-EMPTY", &groups, &curated),
        FoundationKind::ExplicitEmptyGroup
    );
    assert_eq!(
        classify_foundation("DERIVED-UNSUP", &groups, &curated),
        FoundationKind::CuratedDerivedUnsupported
    );
    let closed = compute_kb_closure(&BTreeSet::new(), &groups, &[], &curated);
    assert!(closed.contains("DERIVED-UNSUP"));
    assert!(!closed.contains("FOUND-EMPTY"));
    assert!(!closed.contains("BARE-ZERO"));
}

#[test]
fn diamond_records_hedged_survivors_until_both_cut() {
    let groups = vec![grp("GA", "DIAM", &["PA"]), grp("GB", "DIAM", &["PB"])];
    let kinds = BTreeMap::from([
        ("PA".into(), "finding".into()),
        ("PB".into(), "finding".into()),
        ("DIAM".into(), "analysis".into()),
    ]);
    let cut_a = ablate_premise_set(
        &kinds,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &BTreeSet::from(["PA".into()]),
        &groups,
        &[],
        &BTreeSet::new(),
        &BTreeSet::new(),
    );
    assert!(cut_a.newly_collapsed_non_edge.is_empty());
    assert_eq!(cut_a.hedged_survivors, vec!["DIAM".to_string()]);

    let cut_both = ablate_premise_set(
        &kinds,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &BTreeSet::from(["PA".into(), "PB".into()]),
        &groups,
        &[],
        &BTreeSet::new(),
        &BTreeSet::new(),
    );
    assert_eq!(cut_both.newly_collapsed_non_edge, vec!["DIAM".to_string()]);
}
