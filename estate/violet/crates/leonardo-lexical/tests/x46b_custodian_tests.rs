//! Tests for Study X-46b custodian `N=1,024` worlds, `X-17` `384` fresh probes, domain `B0`,
//! and overlap/canary detection (`<= 350` LOC).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use leonardo_lexical::surface_ir::parse_h46a_proposal;
use leonardo_lexical::x44_study::StudyDomain;
use leonardo_lexical::x44_study::frames::parse_direct_dnf_for_descriptor;
use leonardo_lexical::x46_barb::X46EvalRepr;
use leonardo_lexical::x46_barb::b0_lexical_domains::run_b0_study_case;
use leonardo_lexical::x46_barb::custodian_audit::{
    check_confirm_vs_custodian_disjointness, run_custodian_overlap_audit,
};
use leonardo_lexical::x46_barb::custodian_sanity::run_custodian1024_sanity;
use leonardo_lexical::x46_barb::custodian_seal::{
    build_custodian1024_prompt_docs, equiv_slot_for_root,
};
use leonardo_lexical::x46_barb::custodian1024::generate_custodian1024_worlds;
use leonardo_lexical::x46_barb::x17_fresh384::{
    X17Family, generate_x17_fresh384_probes, score_x17_lexical_baselines,
};
use serde_json::json;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("violet-x46b-test-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn custodian1024_composition_disjointness_and_prompt_docs() {
    let worlds = generate_custodian1024_worlds();
    assert_eq!(worlds.len(), 1024);
    assert_eq!(check_confirm_vs_custodian_disjointness(&worlds), 0);

    let mut per_dom: BTreeMap<StudyDomain, usize> = BTreeMap::new();
    for w in &worlds {
        *per_dom.entry(w.domain).or_insert(0) += 1;
    }
    assert_eq!(per_dom.len(), 4);
    assert!(per_dom.values().all(|&n| n == 256));

    // Sample sanity check across all 4 domains (`16` representative worlds covering all archetypes).
    let sample: Vec<_> = (0..4)
        .flat_map(|d| [0, 192, 208, 224].into_iter().map(move |off| d * 256 + off))
        .map(|i| worlds[i].clone())
        .collect();
    let sanity = run_custodian1024_sanity(&sample).unwrap();
    assert!(sanity.passed, "sample sanity failed: {:?}", sanity.failures);
    assert!((sanity.sanity_rate - 1.0).abs() < 1e-12);

    let docs = build_custodian1024_prompt_docs(&sample).unwrap();
    assert_eq!(docs.len(), 6);
    for (_, doc) in &docs {
        assert_eq!(doc.cases.len(), sample.len());
    }
}

#[test]
fn x17_fresh384_exhaustive_verification_and_zero_lexical_baselines() {
    let probes = generate_x17_fresh384_probes();
    assert_eq!(probes.len(), 384);
    for fam in X17Family::ALL {
        assert_eq!(probes.iter().filter(|p| p.family == fam).count(), 128);
    }
    let scores = score_x17_lexical_baselines(&probes);
    assert_eq!(scores.total_roots, 384);
    assert!(scores.equal_bag_roots >= 96);
    assert_eq!(scores.jaccard_correct, 0);
    assert_eq!(scores.dice_correct, 0);
    assert!(probes.iter().all(|p| p.witness_count >= 1));

    let slots_a = probes
        .iter()
        .filter(|p| equiv_slot_for_root(&p.root_id) == "a")
        .count();
    assert!(slots_a > 100 && slots_a < 284);
}

#[test]
fn b0_lexical_executes_cleanly_across_all_four_domains() {
    for dom in StudyDomain::ALL {
        let iv = dom.int_vars();
        let bv = dom.bool_vars();
        let prompt = format!(
            "Policy correction (tx=25): [X47CUST] Permit {} only when {} >= 20 and {} is true.\nFrame: {} (int: ...)\nExtract authoritative post-correction rule",
            dom.action_noun(),
            iv[1],
            bv[1],
            dom.frame_id()
        );
        let d_dnf = run_b0_study_case(dom, "c-0", &prompt, X46EvalRepr::DirectDnf);
        assert!(
            parse_direct_dnf_for_descriptor(&d_dnf.raw_output, &dom.descriptor(), false).is_ok()
        );

        let d_h46 = run_b0_study_case(dom, "c-0", &prompt, X46EvalRepr::H46a);
        assert!(parse_h46a_proposal(&d_h46.raw_output).is_ok());
    }
}

#[test]
fn overlap_audit_accepts_clean_synthetic_and_flags_arc_or_canary_leak() {
    let root = temp_dir("audit");
    let arc = root.join("arc");
    for p in [
        "candidate/arc_agi_2",
        "candidate/arc_agi_1",
        "grader/arc_agi_2",
        "grader/arc_agi_1",
    ] {
        fs::create_dir_all(arc.join(p)).unwrap();
    }
    let grid = [[1, 2], [3, 4]];
    let cand_obj = json!({ "deadbeef": { "train": [{ "input": grid, "output": grid }], "test": [{ "input": grid }] } });
    let sol_obj = json!({ "deadbeef": [grid] });
    for f in ["training_challenges.json", "evaluation_challenges.json"] {
        fs::write(
            arc.join("candidate/arc_agi_2").join(f),
            cand_obj.to_string(),
        )
        .unwrap();
    }
    fs::write(
        arc.join("candidate/arc_agi_1/evaluation_challenges.json"),
        cand_obj.to_string(),
    )
    .unwrap();
    for f in ["training_solutions.json", "evaluation_solutions.json"] {
        fs::write(arc.join("grader/arc_agi_2").join(f), sol_obj.to_string()).unwrap();
    }
    fs::write(
        arc.join("grader/arc_agi_1/evaluation_solutions.json"),
        sol_obj.to_string(),
    )
    .unwrap();

    let hle_rcpt = root.join("hle_staging_receipt.json");
    fs::write(&hle_rcpt, json!({"status": "blocked_gated_access", "canaries_extracted_from_readme": ["hle:3r2s:canary-xyz"]}).to_string()).unwrap();

    let train_p = root.join("train.jsonl");
    let clean_row = json!({
        "record_id": "rec-1", "study_origin": "X-45", "prompt_sha256": "aaa",
        "input_text": "Clean synthetic training transition", "positive_transition": {}, "negative_transition": {}, "metadata": {}
    });
    fs::write(&train_p, format!("{clean_row}\n")).unwrap();

    let out_ok = root.join("att_ok.json");
    let att = run_custodian_overlap_audit(&train_p, &arc, &hle_rcpt, &root.join("cust"), &out_ok)
        .unwrap();
    assert_eq!(att.overlap_audit, 0);

    let leak_row = json!({
        "record_id": "rec-2", "study_origin": "X-45", "prompt_sha256": "bbb",
        "input_text": "Leaked grid [[1,2],[3,4]] and canary hle:3r2s:canary-xyz",
        "positive_transition": {}, "negative_transition": {}, "metadata": {}
    });
    fs::write(&train_p, format!("{clean_row}\n{leak_row}\n")).unwrap();
    assert!(
        run_custodian_overlap_audit(
            &train_p,
            &arc,
            &hle_rcpt,
            &root.join("cust"),
            &root.join("att_bad.json")
        )
        .is_err()
    );

    let _ = fs::remove_dir_all(&root);
}
