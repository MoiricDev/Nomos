//! Integration tests for Study X-44: `LLGuidance` recursion-free `SurfaceIR` wire schema,
//! matched `Direct-DNF` vs `SurfaceIR` training exporter, `32`-calib + `256`-confirm worlds,
//! `100%` `typed_obs` sanity gate, exact Clopper-Pearson `1 - 0.05/12` math, and 6-contrast scorer.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::{Split, generate_split};
use leonardo_lexical::cir::ProposalStatus;
use leonardo_lexical::surface_ir::{
    LowerOutcome, SurfaceWireAtom, SurfaceWireBranch, SurfaceWireOp, SurfaceWireProposal,
    WireJoin, lower_to_core_cir, parse_surface_wire_proposal,
    surface_ir_json_schema_for_descriptor,
};
use leonardo_lexical::x44_study::{
    ARCHETYPE_NAMES, ArchetypeParams, PER_PROPORTION_ALPHA, RetrievalMode, StudyDomain,
    X44ScoreSplit, X44StudyPromptsDoc, X44StudyReport, X44TrainDataset, build_archetype,
    clopper_pearson_interval, evaluate_paired_contrast, exact_one_sided_sign_test,
    export_x44_train, export_x44_worlds, generate_calib32_worlds, generate_confirm256_worlds,
    p95_latency_ms, retrieve_world_sessions, score_x44_study, serialize_direct_dnf_wire,
};
use llguidance::api::TopLevelGrammar;
use llguidance::toktrie::{TokEnv, TokRxInfo, TokTrie, TokenId, TokenizerEnv};
use llguidance::{Constraint, ParserFactory};
use serde_json::json;

struct ByteTokEnv {
    trie: TokTrie,
}

impl TokenizerEnv for ByteTokEnv {
    fn tok_trie(&self) -> &TokTrie { &self.trie }
    fn tokenize_bytes(&self, s: &[u8]) -> Vec<TokenId> { self.trie.greedy_tokenize(s) }
    fn tokenize_bytes_special(&self, s: &[u8]) -> Vec<TokenId> { self.trie.greedy_tokenize(s) }
}

fn byte_tok_env() -> TokEnv {
    let mut words: Vec<Vec<u8>> = (0u8..=255).map(|b| vec![b]).collect();
    let eos = words.len() as u32;
    words.push(Vec::new());
    let info = TokRxInfo::new(words.len() as u32, eos);
    Arc::new(ByteTokEnv { trie: TokTrie::from(&info, &words) })
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("violet-x44-test-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn surface_wire_schema_compiles_under_llguidance_and_accepts_all_archetypes() {
    let tok_env = byte_tok_env();
    let factory = ParserFactory::new_simple(&tok_env).expect("llguidance ParserFactory");

    for domain in StudyDomain::ALL {
        let desc = domain.descriptor();
        let schema = surface_ir_json_schema_for_descriptor(&desc);
        let schema_str = serde_json::to_string(&schema).unwrap();
        assert!(!schema_str.contains("$ref"), "schema must be recursion-free");

        let g = TopLevelGrammar::from_json_schema(schema);
        for (arch_idx, arch_name) in ARCHETYPE_NAMES.iter().enumerate() {
            let inst = build_archetype(ArchetypeParams {
                domain, arch_idx, variant: 0, t0: 2, t1: 40, t2: 50, t3: 60,
                use_synonyms: false, tag: "LLG",
            });
            let json_str = serde_json::to_string(&inst.wire).unwrap();
            let parser = factory.create_parser(g.clone()).expect("compile llguidance grammar");
            let mut c = Constraint::new(parser);
            let toks = tok_env.tokenize_bytes(json_str.as_bytes());
            for tok in toks {
                let step = c.compute_mask().expect("compute_mask");
                assert!(
                    step.sample_mask.as_ref().is_some_and(|m| m.is_allowed(tok)),
                    "llguidance rejected token for {} / {arch_name} in {json_str}",
                    domain.frame_id()
                );
                let _ = c.commit_token(Some(tok)).expect("commit_token");
            }
            let end_step = c.compute_mask().expect("final mask");
            assert!(
                end_step.is_stop()
                    || end_step.sample_mask.as_ref().is_some_and(|m| m.is_allowed(tok_env.tok_trie().eos_token())),
                "llguidance did not accept EOS for {} / {arch_name}",
                domain.frame_id()
            );
        }
    }
}

#[test]
fn surface_wire_from_core_cir_roundtrips_legacy_confirm() {
    let desc = StudyDomain::AccessControl.descriptor();
    assert!(desc.is_legacy_access_compatible());
    let confirm = generate_split(Split::Confirm);
    assert_eq!(confirm.len(), 64);

    for c in &confirm {
        let wire = SurfaceWireProposal::from_core_cir(&c.gold);
        let raw = serde_json::to_string(&wire).unwrap();
        let parsed = parse_surface_wire_proposal(&raw).expect("parse wire");
        let sir = parsed.to_surface_ir(&desc).expect("to_surface_ir");
        let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, &desc) else {
            panic!("legacy confirm {} failed lowering", c.cluster_id);
        };
        let legacy = lowered.legacy_cir.expect("legacy cir");
        assert_eq!(legacy.status, c.gold.status);
        assert_eq!(legacy.precondition, c.gold.precondition);
        assert_eq!(legacy.rule_dnf, c.gold.rule_dnf);
    }
}

#[test]
fn exact_clopper_pearson_and_simultaneous_contrast_math() {
    let alpha = PER_PROPORTION_ALPHA;
    assert!((alpha - 0.05 / 12.0).abs() < 1e-15);

    let (lo0, hi0) = clopper_pearson_interval(0, 256, alpha);
    assert_eq!(lo0, 0.0);
    // Exact check: (1 - hi0)^256 == alpha/2
    assert!(((1.0 - hi0).powi(256) - alpha * 0.5).abs() < 1e-10);

    let (lo_n, hi_n) = clopper_pearson_interval(256, 256, alpha);
    assert_eq!(hi_n, 1.0);
    assert!((lo_n.powi(256) - alpha * 0.5).abs() < 1e-10);

    let (lo_k, hi_k) = clopper_pearson_interval(30, 256, alpha);
    assert!(lo_k > 0.0 && lo_k < 30.0 / 256.0 && hi_k > 30.0 / 256.0 && hi_k < 1.0);

    // 32 wins, 4 losses out of 256 -> net +28 (+10.94 pp) -> LB > 0 and meets_gain_and_lb!
    let mut chal = vec![true; 256];
    let mut base = vec![true; 256];
    for item in base.iter_mut().take(32) { *item = false; }
    for item in chal.iter_mut().skip(32).take(4) { *item = false; }
    let c = evaluate_paired_contrast("c_test", "test", "chal", "base", &chal, &base);
    assert_eq!(c.wins, 32);
    assert_eq!(c.losses, 4);
    assert_eq!(c.net_wins, 28);
    assert!(c.simultaneous_lb > 0.0);
    assert!(c.meets_gain_and_lb);
    assert_eq!(c.verdict, "PROMOTE_ELIGIBLE");

    // Sign test sanity: 3 wins / 3 discordant -> p = 0.125
    assert!((exact_one_sided_sign_test(3, 3) - 0.125).abs() < 1e-12);
    assert!((p95_latency_ms(&[10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0]) - 100.0).abs() < 1e-9);
}

#[test]
fn export_x44_train_is_matched_z3_verified_and_zero_overlap() {
    let dir = temp_dir("train");
    let manifest = export_x44_train(&dir).expect("export_x44_train");
    assert_eq!(manifest.total_roots, 1536);
    assert_eq!(manifest.overlap_audit.id_overlap_dev, 0);
    assert_eq!(manifest.overlap_audit.id_overlap_confirm, 0);
    assert_eq!(manifest.overlap_audit.prose_overlap_dev, 0);
    assert_eq!(manifest.overlap_audit.prose_overlap_confirm, 0);
    assert_eq!(manifest.overlap_audit.prose_overlap_x44_screen, 0);
    assert_eq!(manifest.overlap_audit.prose_overlap_calib32, 0);
    assert_eq!(manifest.overlap_audit.prose_overlap_confirm256, 0);
    assert_eq!(manifest.overlap_audit.unique_train_prose, 1536);

    let dnf_raw = fs::read_to_string(dir.join("train_x44_direct_dnf.json")).unwrap();
    let sir_raw = fs::read_to_string(dir.join("train_x44_surface_ir.json")).unwrap();
    let dnf_ds: X44TrainDataset = serde_json::from_str(&dnf_raw).unwrap();
    let sir_ds: X44TrainDataset = serde_json::from_str(&sir_raw).unwrap();
    assert_eq!(dnf_ds.accept_examples.len(), 1536);
    assert_eq!(sir_ds.accept_examples.len(), 1536);
    let uniq_ids: std::collections::BTreeSet<&str> = dnf_ds.accept_examples.iter().map(|e| e.cluster_id.as_str()).collect();
    assert_eq!(uniq_ids.len(), 1536, "all 1,536 training cluster_ids must be unique");
    for (a, b) in dnf_ds.accept_examples.iter().zip(sir_ds.accept_examples.iter()) {
        assert_eq!(a.cluster_id, b.cluster_id);
        assert_eq!(a.domain, b.domain);
        assert_eq!(a.archetype, b.archetype);
    }
    for name in ARCHETYPE_NAMES {
        let cnt = *manifest.archetype_counts.get(name).unwrap_or(&0);
        assert!(cnt == 84 || cnt == 88, "archetype {name} unbalanced count={cnt}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn export_x44_worlds_passes_100pct_sanity_and_synonym_discrimination() {
    let calib = generate_calib32_worlds();
    let confirm = generate_confirm256_worlds();
    assert_eq!(calib.len(), 32);
    assert_eq!(confirm.len(), 256);
    assert!(calib.iter().all(|w| w.sessions.len() == 8));
    assert!(confirm.iter().all(|w| w.sessions.len() == 8));

    // Verify zero-stem synonym worlds are missed by Lexical while non-synonym worlds hit s5.
    let (mut syn_tot, mut syn_lex_hits, mut std_tot, mut std_lex_hits) = (0, 0, 0, 0);
    for w in calib.iter().chain(confirm.iter()) {
        let s5 = w.sessions.iter().find(|(sid, _, _)| sid == &w.target_session_id).expect("s5");
        assert!(s5.2.iter().all(|t| t.content.len() <= 260), "s5 turn > 260 B in {}", w.cluster_id);
        let out = retrieve_world_sessions(w, RetrievalMode::Lexical).expect("lexical retrieve");
        if out.summary.target_session_hit {
            assert!(out.packet.contains(&w.rule_prose), "truncated rule_prose in {}", w.cluster_id);
        }
        if w.subset == leonardo_lexical::x44_study::X44WorldSubset::Calib {
            if w.is_synonym_world {
                syn_tot += 1;
                if out.summary.target_session_hit { syn_lex_hits += 1; }
            } else {
                std_tot += 1;
                if out.summary.target_session_hit { std_lex_hits += 1; }
            }
        }
    }
    assert!(syn_tot > 0 && syn_lex_hits == 0, "Lexical should miss zero-stem s5 ({syn_lex_hits}/{syn_tot})");
    assert!(std_lex_hits == std_tot, "Lexical should hit canonical s5 ({std_lex_hits}/{std_tot})");

    let dir = temp_dir("worlds");
    let manifest = export_x44_worlds(&dir).expect("export_x44_worlds");
    assert_eq!(manifest.prompts_paths.len(), 10);
    for key in [
        "calib_lexical_direct_dnf", "calib_hybrid_surface_ir",
        "confirm256_lexical_direct_dnf", "confirm256_hybrid_surface_ir",
        "legacy_confirm_direct_dnf", "legacy_confirm_surface_ir",
    ] {
        let raw = fs::read_to_string(&manifest.prompts_paths[key]).unwrap();
        assert!(!raw.contains("\"gold\""), "gold leaked in {key}");
        assert!(!raw.contains("\"stratum\""), "stratum leaked in {key}");
        let doc: X44StudyPromptsDoc = serde_json::from_str(&raw).unwrap();
        assert_eq!(doc.schema, "violet-x44-study-prompts-v1");
        assert_eq!(doc.system_prompts.len(), 4);
        assert_eq!(doc.schemas.len(), 4);
        for c in &doc.cases {
            assert!(doc.system_prompts.contains_key(&c.domain));
            assert!(doc.schemas.contains_key(&c.domain));
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn score_x44_study_tracks_six_contrasts_overflow_and_shadow_f185() {
    let runs = temp_dir("score");
    let calib = generate_calib32_worlds();

    let write_drafts = |slot: &str, file: &str, drafts: Vec<FrozenDraft>| {
        let d = runs.join(slot);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(file), serde_json::to_string_pretty(&json!({ "drafts": drafts })).unwrap()).unwrap();
    };

    // Build synthetic drafts:
    // - x44-surface-ir/hybrid: 100% oracle gold (except world 0 triggers explicit DNF overflow!)
    // - x44-surface-ir/lexical: misses synonym worlds
    // - x44-direct-dnf/{lexical,hybrid}: 50% correct
    // - theta0-sft1/lexical: misses all groundable worlds
    let mut overflow_wire = SurfaceWireProposal::ground(
        vec![],
        SurfaceWireOp::And,
        vec![
            SurfaceWireBranch::new(false, WireJoin::Or, vec![
                SurfaceWireAtom::var_cmp("role_level", leonardo_lexical::cir::CmpOp::Ge, 1),
                SurfaceWireAtom::var_cmp("risk_score", leonardo_lexical::cir::CmpOp::Le, 30),
                SurfaceWireAtom::var_cmp("load_pct", leonardo_lexical::cir::CmpOp::Le, 40),
            ]),
            SurfaceWireBranch::new(false, WireJoin::Or, vec![
                SurfaceWireAtom::var_cmp("quota_used", leonardo_lexical::cir::CmpOp::Le, 50),
                SurfaceWireAtom::bool_var("mfa", true),
                SurfaceWireAtom::bool_var("verified", true),
            ]),
        ],
    );
    overflow_wire.status = ProposalStatus::Ground; // 3x3 = 9 DNF clauses > max_dnf_clauses (8)!

    let mk = |cid: &str, model: &str, raw: String| FrozenDraft {
        cluster_id: cid.into(), model_id: model.into(), decoding_mode: "constrained".into(),
        raw_output: raw, latency_ms: 45.0, prompt_tokens: None, completion_tokens: None, error: None, ticks: None,
    };

    let mut d_t0_lex = Vec::new();
    let mut d_dnf_lex = Vec::new();
    let mut d_dnf_hyb = Vec::new();
    let mut d_sir_lex = Vec::new();
    let mut d_sir_hyb = Vec::new();
    let mut dom_cnt: BTreeMap<StudyDomain, usize> = BTreeMap::new();

    for (i, w) in calib.iter().enumerate() {
        *dom_cnt.entry(w.domain).or_insert(0) += 1;
        let gold_dnf = serialize_direct_dnf_wire(&w.gold_direct_dnf).unwrap();
        let gold_sir = serde_json::to_string(&w.gold_wire).unwrap();
        let bad_dnf = r#"{"status":"abstain_ambiguous","precondition":[],"rule_dnf":[]}"#.to_string();
        let bad_sir = serde_json::to_string(&SurfaceWireProposal::abstain_ambiguous()).unwrap();

        d_t0_lex.push(mk(&w.cluster_id, "theta0-sft1", if w.kind.expects_ground() { bad_dnf.clone() } else { gold_dnf.clone() }));
        d_dnf_lex.push(mk(&w.cluster_id, "x44-direct-dnf", if i % 2 == 0 { gold_dnf.clone() } else { bad_dnf.clone() }));
        d_dnf_hyb.push(mk(&w.cluster_id, "x44-direct-dnf", if i % 2 == 0 || w.is_synonym_world { gold_dnf.clone() } else { bad_dnf.clone() }));
        d_sir_lex.push(mk(&w.cluster_id, "x44-surface-ir", if w.is_synonym_world { bad_sir.clone() } else { gold_sir.clone() }));
        d_sir_hyb.push(mk(&w.cluster_id, "x44-surface-ir", if i == 0 { serde_json::to_string(&overflow_wire).unwrap() } else { gold_sir }));
    }

    write_drafts("x44-study-calib-theta0-sft1", "drafts_theta0-sft1_calib_lexical.json", d_t0_lex);
    write_drafts("x44-study-calib-x44-direct-dnf", "drafts_x44-direct-dnf_calib_lexical.json", d_dnf_lex);
    write_drafts("x44-study-calib-x44-direct-dnf", "drafts_x44-direct-dnf_calib_hybrid.json", d_dnf_hyb);
    write_drafts("x44-study-calib-x44-surface-ir", "drafts_x44-surface-ir_calib_lexical.json", d_sir_lex);
    write_drafts("x44-study-calib-x44-surface-ir", "drafts_x44-surface-ir_calib_hybrid.json", d_sir_hyb);

    let out_dir = runs.join("eval");
    let rep: X44StudyReport = score_x44_study(&runs, X44ScoreSplit::Calib, 2_500, &out_dir).expect("score calib");
    assert_eq!(rep.contrasts.len(), 6);
    assert_eq!(rep.arm_summaries["x44-surface-ir/hybrid"].out_of_contract_dnf_overflow, 1);
    assert_eq!(rep.arm_summaries["x44-surface-ir/hybrid"].joint_successes, 31);
    assert!(rep.promotion_gate.is_some());
    assert!(rep.shadow_f185.is_some());
    assert!(out_dir.join("x44_study_calib_report.json").exists());
    let _ = fs::remove_dir_all(&runs);
}
