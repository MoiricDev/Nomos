use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct Catalog {
    pub comparisons: BTreeMap<String, String>, // ID -> precommitted cohort
    pub gates: Vec<String>,
}

pub fn catalog() -> Catalog {
    let mut comparisons = BTreeMap::new();
    let mut add = |cohort: &str, controls: &[&str]| {
        for control in controls {
            comparisons.insert(format!("{cohort}.{control}"), cohort.to_owned());
        }
    };
    for source in [
        "h1.conceptarc",
        "h1.cogs",
        "h1.cogent_b",
        "h2.rung2",
        "h2.rung3",
    ] {
        add(source, &["operator_off", "direct", "hosted"]);
    }
    for rung in ["h2.fresh_rung2", "h2.fresh_rung3"] {
        add(rung, &["operator_off"]);
    }
    for source in ["h3.scienceworld", "h3.longmemeval"] {
        add(source, &["flat_off", "hosted"]);
        add(
            &format!("{source}_correction"),
            &["flat_on", "structured_off"],
        );
    }
    let mut gates = Vec::new();
    for (lane, checks) in [
        (
            "h1",
            &[
                "custody_and_blind_grading",
                "dependencies_and_budget",
                "competent_controls",
                "four_cells",
                "shared_engine_and_raw_modality",
                "recoding_and_noop",
                "changed_rule_pairs",
                "fresh_compositions",
            ][..],
        ),
        (
            "h2",
            &[
                "custody_and_blind_grading",
                "dependencies_and_budget",
                "competent_controls",
                "four_cells",
                "legal_inputs_and_parser",
                "association_positive",
                "rename_and_noop",
                "changed_pairs",
                "operator_restore",
            ][..],
        ),
        (
            "h3",
            &[
                "custody_and_blind_grading",
                "dependencies_and_budget",
                "competent_controls",
                "four_cells",
                "authenticated_correction",
                "restart_and_duplicate_replay",
                "identical_evidence",
                "binding_shuffle_and_rescue",
                "unrelated_facts_preserved",
                "native_action_and_answer_scoring",
            ][..],
        ),
    ] {
        gates.extend(checks.iter().map(|check| format!("{lane}.{check}")));
    }
    Catalog { comparisons, gates }
}
