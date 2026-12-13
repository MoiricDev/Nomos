//! Integration tests for Study `X-44-Screen`: `2 x 32` disjoint generator, `100%` `typed_obs`
//! sanity gate, 5-view public exporter, `alpha_direct` inverse mapping, and `score-x44-screen`.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::Split;
use leonardo_lexical::cir::{
    CirAtom, CirProposal, DescriptorProposal, SpecFrameDescriptor, VarName, domain_smt2,
    public_smt_vars,
};
use leonardo_lexical::x41::quotient::check_pair_session;
use leonardo_lexical::x44_screen::export::X44ExportedPromptsDoc;
use leonardo_lexical::x44_screen::score::{X44_K1_ARMS, X44_MENU3_ARMS, X44_MENU3_VIEWS};
use leonardo_lexical::x44_screen::{
    X44Panel, X44PromptView, X44Root, X44RootKind, export_x44_screen, generate_x44_screen_roots,
    legacy_to_panel_bijection, parse_alpha_direct_to_legacy, run_x44_sanity, score_x44_screen,
};
use leonardo_verify::bitemporal::types::{MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES};
use leonardo_verify::z3_pool::Z3Session;
use serde_json::{Value, json};

fn fresh_temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("violet_x44_screen_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create temp test dir");
    p
}

#[test]
fn x44_screen_panel_composition_and_100_pct_typed_obs_sanity() {
    let roots = generate_x44_screen_roots();
    assert_eq!(roots.len(), 64);

    for panel in X44Panel::ALL {
        let sub: Vec<&X44Root> = roots.iter().filter(|r| r.panel == panel).collect();
        assert_eq!(sub.len(), 32);
        assert_eq!(sub.iter().filter(|r| r.kind == X44RootKind::SufficientUnique).count(), 24);
        assert_eq!(sub.iter().filter(|r| r.kind == X44RootKind::SufficientContradictory).count(), 2);
        assert_eq!(sub.iter().filter(|r| r.kind == X44RootKind::InsufficientAmbiguous).count(), 2);
        assert_eq!(sub.iter().filter(|r| r.kind == X44RootKind::FrameCollision).count(), 4);
        for (i, r) in sub.iter().enumerate() {
            assert_eq!(r.cluster_id, format!("{}-{i:02}", panel.id_prefix()));
        }
    }

    let receipt = run_x44_sanity(&roots).expect("sanity check should execute");
    assert!(receipt.passed, "sanity gate failed: {:?}", receipt.failures);
    assert!((receipt.sanity_rate - 1.0).abs() < 1e-12);
    assert_eq!(receipt.overlap_id_count, 0);
    assert_eq!(receipt.overlap_prose_count, 0);
    assert_eq!(receipt.duplicate_internal_prose_count, 0);
    assert_eq!(receipt.bitemporal_passed, 64);
    assert_eq!(receipt.lexical_index_passed, 64);
    assert_eq!(receipt.surface_ir_lowering_passed, 48);
    assert_eq!(receipt.z3_varisat_mismatches, 0);
    assert_eq!(receipt.controls_rejected_naive_ground, 8);
    assert_eq!(receipt.frame_collision_epoch_e_abstain, 8);
    assert_eq!(receipt.frame_collision_epoch_e1_ground, 8);
    assert!(receipt.max_durable_bytes <= MAX_DURABLE_STATE_BYTES);
    assert!(receipt.max_visible_read_bytes <= MAX_VISIBLE_READ_BYTES);
}

#[test]
fn export_x44_screen_produces_valid_public_schemas_with_zero_gold_leakage() {
    let dir = fresh_temp_dir("export");
    let manifest = export_x44_screen(&dir).expect("export_x44_screen must pass");
    assert!(dir.join("sanity_receipt.json").exists());
    assert!(dir.join("manifest.json").exists());
    assert_eq!(manifest.prompts_sha256.len(), 5);

    let expected_counts = [
        (X44PromptView::Canonical, 64usize, "role_level"),
        (X44PromptView::AlphaDirectPanelA, 32, "valve_tier"),
        (X44PromptView::AlphaDirectPanelB, 32, "acuity_tier"),
        (X44PromptView::AlphaBound, 64, "role_level"),
        (X44PromptView::Raw, 64, "role_level"),
    ];

    for (view, exp_n, expected_var) in expected_counts {
        let p = dir.join(view.prompt_filename());
        let raw = fs::read_to_string(&p).expect("read exported prompt file");
        let val: Value = serde_json::from_str(&raw).expect("valid JSON");
        let cases = val["cases"].as_array().expect("cases array");
        assert_eq!(cases.len(), exp_n);
        for c in cases {
            let obj = c.as_object().expect("case object");
            assert!(obj.contains_key("cluster_id"), "must flatten PublicPromptCase");
            assert!(obj.contains_key("user_prompt"));
            assert!(!obj.contains_key("gold"), "zero gold leakage allowed");
            assert!(!obj.contains_key("stratum"), "zero stratum leakage allowed");
            assert!(!obj.contains_key("ambiguity_pair"), "zero ambiguity_pair leakage");
        }
        let doc: X44ExportedPromptsDoc = serde_json::from_str(&raw).expect("ExportedPromptsDoc");
        assert_eq!(doc.split, Split::Train);
        assert_eq!(doc.count, exp_n);
        let var_enum = doc.cir_json_schema["properties"]["precondition"]["items"]["properties"]
            ["var"]["enum"]
            .as_array()
            .expect("var enum");
        assert_eq!(var_enum.len(), 8);
        assert!(var_enum.iter().any(|v| v.as_str() == Some(expected_var)));
        assert!(doc.system_prompt.contains(expected_var));
        if view == X44PromptView::AlphaBound {
            assert!(doc.cases[0].user_prompt.contains("Public Symbol Binding Table"));
        }
        if view == X44PromptView::Raw {
            assert!(doc.cases[0].user_prompt.contains("Retrieved Bitemporal Evidence Packet"));
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn alpha_direct_inverse_mapping_roundtrips_all_groundable_panels_and_rejects_foreign_vars() {
    let roots = generate_x44_screen_roots();
    let legacy = SpecFrameDescriptor::legacy_access_v1();
    let mut z3 = Z3Session::verify_default(public_smt_vars(), domain_smt2()).unwrap();

    for root in roots.iter().filter(|r| r.kind == X44RootKind::SufficientUnique) {
        let ren = legacy_to_panel_bijection(root.panel);
        let dp = DescriptorProposal::from_legacy(&root.gold, &legacy);
        let pre: Vec<_> = dp.precondition.iter().map(|a| a.rename(&ren).unwrap()).collect();
        let dnf: Vec<Vec<_>> = dp
            .rule_dnf
            .iter()
            .map(|c| c.iter().map(|a| a.rename(&ren).unwrap()).collect())
            .collect();
        let raw_alpha = serde_json::to_string(&json!({
            "status": "ground",
            "precondition": pre,
            "rule_dnf": dnf,
        }))
        .unwrap();
        let roundtripped = parse_alpha_direct_to_legacy(&raw_alpha, root.panel, false)
            .expect("valid alpha_direct JSON must inverse-map cleanly");
        assert!(
            check_pair_session(&root.gold, &roundtripped, &mut z3).equivalent,
            "inverse mapping drifted for {}",
            root.cluster_id
        );
    }

    // Foreign legacy variable name MUST be rejected in alpha_direct mode!
    let bad = r#"{"status":"ground","precondition":[],"rule_dnf":[[{"var":"risk_score","op":"<=","val":40}]]}"#;
    assert!(parse_alpha_direct_to_legacy(bad, X44Panel::PanelA, false).is_err());
    assert!(parse_alpha_direct_to_legacy(bad, X44Panel::PanelB, false).is_err());
}

fn gold_json_for_view(root: &X44Root, view: X44PromptView, fail: bool) -> String {
    let prop = if fail {
        // Deliberately wrong but syntactically valid ground proposal (wrong boundary / flipped polarity).
        CirProposal::ground(vec![], vec![vec![CirAtom::bool_is(VarName::Mfa, false)]])
    } else {
        root.gold.clone()
    };
    if matches!(view, X44PromptView::AlphaDirectPanelA | X44PromptView::AlphaDirectPanelB) {
        let ren = legacy_to_panel_bijection(root.panel);
        let dp = DescriptorProposal::from_legacy(&prop, &SpecFrameDescriptor::legacy_access_v1());
        let pre: Vec<_> = dp.precondition.iter().map(|a| a.rename(&ren).unwrap()).collect();
        let dnf: Vec<Vec<_>> = dp
            .rule_dnf
            .iter()
            .map(|c| c.iter().map(|a| a.rename(&ren).unwrap()).collect())
            .collect();
        serde_json::to_string(&json!({
            "status": prop.status,
            "precondition": pre,
            "rule_dnf": dnf,
        }))
        .unwrap()
    } else {
        serde_json::to_string(&prop).unwrap()
    }
}

fn write_synthetic_runs(runs_dir: &Path, roots: &[X44Root], common_fail_ids: &BTreeSet<&str>) {
    let wrong_alt = CirProposal::ground(vec![], vec![vec![CirAtom::bool_is(VarName::Verified, false)]]);
    for arm in X44_K1_ARMS {
        let adir = runs_dir.join(format!("x44-screen-{arm}"));
        fs::create_dir_all(&adir).unwrap();
        for view in X44PromptView::ALL {
            let subset: Vec<&X44Root> = match view {
                X44PromptView::AlphaDirectPanelA => roots.iter().filter(|r| r.panel == X44Panel::PanelA).collect(),
                X44PromptView::AlphaDirectPanelB => roots.iter().filter(|r| r.panel == X44Panel::PanelB).collect(),
                _ => roots.iter().collect(),
            };
            let drafts: Vec<FrozenDraft> = subset
                .iter()
                .map(|r| {
                    let fail = common_fail_ids.contains(r.cluster_id.as_str())
                        || (arm == "theta0-sft1"
                            && view == X44PromptView::AlphaBound
                            && r.cluster_id == "x44-scr-a-10")
                        || (arm == "theta0-sft1"
                            && view == X44PromptView::AlphaDirectPanelA
                            && r.cluster_id == "x44-scr-a-11");
                    let raw_output = if arm == "theta0-sft1"
                        && view == X44PromptView::AlphaBound
                        && common_fail_ids.contains(r.cluster_id.as_str())
                    {
                        // Make shadow disagree with canonical on one common failure so shadow_f185 prevents wrong adm.
                        serde_json::to_string(&wrong_alt).unwrap()
                    } else {
                        gold_json_for_view(r, view, fail)
                    };
                    FrozenDraft {
                        cluster_id: r.cluster_id.clone(),
                        model_id: arm.into(),
                        decoding_mode: "constrained".into(),
                        raw_output,
                        latency_ms: 42.0,
                        prompt_tokens: Some(120),
                        completion_tokens: Some(30),
                        error: None,
                        ticks: None,
                    }
                })
                .collect();
            let doc = json!({
                "schema": "violet-x44-screen-frozen-drafts-v1",
                "split": "train",
                "model_id": arm,
                "decoding_mode": "constrained",
                "k_ticks": 1,
                "drafts": drafts,
            });
            fs::write(
                adir.join(format!("drafts_{arm}_{}_k1.json", view.as_str())),
                serde_json::to_vec_pretty(&doc).unwrap(),
            )
            .unwrap();
        }
    }

    for arm in X44_MENU3_ARMS {
        let adir = runs_dir.join(format!("x44-screen-{arm}"));
        for view_str in X44_MENU3_VIEWS {
            let view = if view_str == "canonical" { X44PromptView::Canonical } else { X44PromptView::Raw };
            let cases: Vec<Value> = roots
                .iter()
                .map(|r| {
                    let fail = common_fail_ids.contains(r.cluster_id.as_str());
                    let drafts: Vec<FrozenDraft> = (0..3)
                        .map(|d_idx| {
                            let raw_output = if arm == "theta0-sft1" && r.cluster_id == "x44-scr-a-12" && d_idx == 2 {
                                serde_json::to_string(&wrong_alt).unwrap()
                            } else {
                                gold_json_for_view(r, view, fail)
                            };
                            FrozenDraft {
                                cluster_id: r.cluster_id.clone(),
                                model_id: arm.into(),
                                decoding_mode: "constrained".into(),
                                raw_output,
                                latency_ms: 50.0,
                                prompt_tokens: Some(120),
                                completion_tokens: Some(30),
                                error: None,
                                ticks: None,
                            }
                        })
                        .collect();
                    json!({ "cluster_id": r.cluster_id, "drafts": drafts })
                })
                .collect();
            let doc = json!({
                "schema": "violet-x44-screen-menu3-v1",
                "arm_id": arm,
                "view": view_str,
                "cases": cases,
            });
            fs::write(
                adir.join(format!("menu3_{arm}_{view_str}.json")),
                serde_json::to_vec_pretty(&doc).unwrap(),
            )
            .unwrap();
        }
    }
}

#[test]
fn score_x44_screen_synthetic_smoke_verifies_open_x44_and_hold_x44_gates() {
    let roots = generate_x44_screen_roots();

    // Case 1: 5 qualifying common residuals in Panel A + 4 in Panel B => OPEN_X44!
    let dir_open = fresh_temp_dir("score_open");
    let runs_open = dir_open.join("runs");
    let out_open = dir_open.join("out");
    let fails_open = BTreeSet::from([
        "x44-scr-a-00", "x44-scr-a-01", "x44-scr-a-02", "x44-scr-a-03", "x44-scr-a-04",
        "x44-scr-b-00", "x44-scr-b-01", "x44-scr-b-02", "x44-scr-b-03",
    ]);
    write_synthetic_runs(&runs_open, &roots, &fails_open);
    let rep_open = score_x44_screen(&runs_open, 10_000, &out_open).expect("score OPEN_X44");
    assert_eq!(rep_open.panel_a.qualifying_common_residuals, 5);
    assert_eq!(rep_open.panel_b.qualifying_common_residuals, 4);
    assert_eq!(rep_open.panel_a.qualifying_union_strict, 5);
    assert_eq!(rep_open.panel_b.qualifying_union_strict, 4);
    assert_eq!(rep_open.opening_verdict, "OPEN_X44");
    assert_eq!(rep_open.alpha_direct_vs_bound.len(), 8);
    assert!(rep_open.shadow_f185.two_view_canonical_vs_alpha_bound.disagreements_total >= 1);
    assert!(rep_open.shadow_f185.theta0_menu3_canonical_q_ge_2 >= 1);
    assert!(out_open.join("x44_screen_report.json").exists());

    // Case 2: 5 in Panel A + 3 in Panel B (< 4) => HOLD_X44!
    let dir_hold = fresh_temp_dir("score_hold");
    let runs_hold = dir_hold.join("runs");
    let out_hold = dir_hold.join("out");
    let fails_hold = BTreeSet::from([
        "x44-scr-a-00", "x44-scr-a-01", "x44-scr-a-02", "x44-scr-a-03", "x44-scr-a-04",
        "x44-scr-b-00", "x44-scr-b-01", "x44-scr-b-02",
    ]);
    write_synthetic_runs(&runs_hold, &roots, &fails_hold);
    let rep_hold = score_x44_screen(&runs_hold, 10_000, &out_hold).expect("score HOLD_X44");
    assert_eq!(rep_hold.panel_a.qualifying_common_residuals, 5);
    assert_eq!(rep_hold.panel_b.qualifying_common_residuals, 3);
    assert_eq!(rep_hold.opening_verdict, "HOLD_X44");

    let _ = fs::remove_dir_all(&dir_open);
    let _ = fs::remove_dir_all(&dir_hold);
}
