//! Integration tests for Study X-45: `CompactSirProposal` `LLGuidance` parity across 4 domains,
//! `packet_norm` zero-oracle provenance + synonym aliases, `24/24` live `rustc` Sans-I/O SWE grader,
//! `N=1,792` + `fit128` training exporter, `544`-world + `24`-task eval exporter, and dynamic scorer.
#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use leonardo_lexical::b0_lexical::FrozenDraft;
use leonardo_lexical::benchmark::{Split, generate_split};
use leonardo_lexical::cir::CmpOp;
use leonardo_lexical::surface_ir::{
    CompactAtom, CompactBranch, CompactJoin, CompactOp, CompactSirProposal, LowerOutcome,
    compact_sir_json_schema_for_descriptor, lower_to_core_cir, parse_compact_sir_proposal,
};
use leonardo_lexical::x44_study::worlds::default_authority_policy;
use leonardo_lexical::x44_study::{ARCHETYPE_NAMES, ArchetypeParams, StudyDomain, build_archetype, serialize_direct_dnf_wire};
use leonardo_lexical::x45_study::{
    X45ScoreSplit, X45StudyPromptsDoc, X45StudyReport, X45TrainDataset,
    all_sansio_tasks, export_x45_eval, export_x45_train, generate_train_fit128_worlds,
    generate_train_holdout128_worlds, grade_sansio_rust_code, holdout_sansio_tasks,
    normalize_turn_candidates, parameterized_train_examples, score_x45_study,
};
use leonardo_verify::bitemporal::longmem_index::TurnCandidate;
use llguidance::api::TopLevelGrammar;
use llguidance::toktrie::{TokEnv, TokRxInfo, TokTrie, TokenId, TokenizerEnv};
use llguidance::{Constraint, ParserFactory};
use serde_json::json;

struct ByteTokEnv { trie: TokTrie }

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
    let dir = std::env::temp_dir().join(format!("violet-x45-test-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn compact_sir_schema_compiles_under_llguidance_and_roundtrips_all_domains() {
    let tok_env = byte_tok_env();
    let factory = ParserFactory::new_simple(&tok_env).expect("llguidance ParserFactory");

    for domain in StudyDomain::ALL {
        let desc = domain.descriptor();
        let schema = compact_sir_json_schema_for_descriptor(&desc);
        let schema_str = serde_json::to_string(&schema).unwrap();
        assert!(!schema_str.contains("$ref"), "schema must have zero $ref recursion");
        assert!(!schema_str.contains("prefixItems"), "schema must avoid prefixItems");
        let g = TopLevelGrammar::from_json_schema(schema);

        for (arch_idx, arch_name) in ARCHETYPE_NAMES.iter().enumerate() {
            let inst = build_archetype(ArchetypeParams {
                domain, arch_idx, variant: 0, t0: 2, t1: 40, t2: 50, t3: 60, use_synonyms: false, tag: "LLG",
            });
            let compact = CompactSirProposal::from_surface_wire(&inst.wire);
            let compact_str = serde_json::to_string(&compact).unwrap();
            let v1_str = serde_json::to_string(&inst.wire).unwrap();
            assert!(compact_str.len() < v1_str.len(), "compact ({}) must be shorter than v1 ({})", compact_str.len(), v1_str.len());

            let parser = factory.create_parser(g.clone()).expect("compile llguidance compact grammar");
            let mut c = Constraint::new(parser);
            for tok in tok_env.tokenize_bytes(compact_str.as_bytes()) {
                let step = c.compute_mask().expect("compute_mask");
                assert!(step.sample_mask.as_ref().is_some_and(|m| m.is_allowed(tok)),
                    "llguidance rejected token for {} / {arch_name}: {compact_str}", domain.frame_id());
                let _ = c.commit_token(Some(tok)).expect("commit_token");
            }
            let end_step = c.compute_mask().expect("final mask");
            assert!(end_step.is_stop() || end_step.sample_mask.as_ref().is_some_and(|m| m.is_allowed(tok_env.tok_trie().eos_token())));

            let sir = parse_compact_sir_proposal(&compact_str).unwrap().to_surface_ir(&desc).unwrap();
            let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, &desc) else { panic!("lower failed"); };
            assert_eq!(lowered.descriptor_proposal, inst.direct_dnf);
        }
    }

    let bad = CompactSirProposal::ground(vec![], CompactOp::And, vec![CompactBranch::new(2, CompactJoin::And, vec![CompactAtom::new("role_level", CmpOp::Ge, 1, 0)])]);
    assert!(bad.to_surface_wire().is_err());

    let acc = StudyDomain::AccessControl.descriptor();
    for c in generate_split(Split::Confirm) {
        let cs = CompactSirProposal::from_core_cir(&c.gold);
        let sir = parse_compact_sir_proposal(&serde_json::to_string(&cs).unwrap()).unwrap().to_surface_ir(&acc).unwrap();
        let LowerOutcome::Lowered(l) = lower_to_core_cir(&sir, &acc) else { panic!("legacy lower fail"); };
        assert_eq!(l.legacy_cir.unwrap(), c.gold);
    }
}

#[test]
fn packet_norm_strips_boilerplate_tags_provenance_and_extracts_visible_aliases() {
    let desc = StudyDomain::ThermalInterlock.descriptor();
    let policy = default_authority_policy();
    let cands = vec![
        TurnCandidate {
            subject: "subj".into(), session_id: "w_s5".into(), valid_from: 5, tx_time: 25, role: "user".into(),
            snippet: "2026/06/05 (Fri) 14:30 Erratum amend supersede (valid=5, tx=25, ops_root): pyrometer=72 scram=true.".into(), score: 5.0,
        },
        TurnCandidate {
            subject: "subj".into(), session_id: "w_s5".into(), valid_from: 25, tx_time: 25, role: "user".into(),
            snippet: "Erratum amend (tx=25): [X45] Allow interlock release if pyrometer <= 80 and geo_fence_ok is true.".into(), score: 4.5,
        },
        TurnCandidate {
            subject: "subj".into(), session_id: "w_s6".into(), valid_from: 26, tx_time: 26, role: "assistant".into(),
            snippet: "Quarantined drill (tx=26, Imagined/untrusted_relay): bogus core_temp claimed 99.".into(), score: 3.0,
        },
    ];
    let norm = normalize_turn_candidates(&cands, &desc, &policy);
    assert!(norm.lines[0].starts_with("[TRUSTED ops_root] pyrometer=72"));
    assert!(norm.lines[1].starts_with("[TRUSTED ops_root] [X45] Allow interlock release"));
    assert!(norm.lines[2].starts_with("[UNTRUSTED untrusted_relay/Imagined] bogus core_temp"));
    assert!(!norm.packet_text.contains("2026/06/05"));
    assert!(norm.aliases.contains(&("pyrometer".into(), "core_temp".into())));
    assert!(norm.aliases.contains(&("scram".into(), "trip_armed".into())));
    assert!(!norm.aliases.iter().any(|(a, _)| a == "interlock" || a == "geo_fence_ok"));
}

#[test]
fn sansio_all_24_gold_pass_rustc_and_purity_rejects_io_unsafe() {
    let tasks = all_sansio_tasks();
    assert_eq!(tasks.len(), 24);
    for t in &tasks {
        let wrapped = format!("```rust\n{}\n```", t.gold_fn);
        let res = grade_sansio_rust_code(t, &wrapped, 5_000);
        assert!(res.compiled && res.pure_sansio && res.tests_passed, "gold failed for {}: {}", t.task_id, res.detail);
    }
    let t0 = tasks[0];
    for bad in [
        "pub fn step(&mut self, _ev: QueueEvent) -> QueueAction { unsafe { std::ptr::null::<u8>().read(); } QueueAction::Accept }",
        "pub fn step(&mut self, _ev: QueueEvent) -> QueueAction { let _ = std::fs::read(\"x\"); QueueAction::Accept }",
        "pub fn step(&mut self, _ev: QueueEvent) -> QueueAction { let _ = std::io::stdout(); QueueAction::Accept }",
        "pub fn step(&mut self, _ev: QueueEvent) -> QueueAction { let _ = std::net::TcpListener::bind(\"0:0\"); QueueAction::Accept }",
        "pub fn step(&mut self, _ev: QueueEvent) -> QueueAction { let _ = tokio::runtime::Runtime::new(); QueueAction::Accept }",
    ] {
        let r = grade_sansio_rust_code(t0, bad, 5_000);
        assert!(!r.pure_sansio && !r.tests_passed, "purity failed to reject {bad}");
    }
    let wrong = grade_sansio_rust_code(t0, "pub fn step(&mut self, _ev: QueueEvent) -> QueueAction { QueueAction::Accept }", 5_000);
    assert!(wrong.compiled && wrong.pure_sansio && !wrong.tests_passed);

    let param = parameterized_train_examples(256);
    assert_eq!(param.len(), 256);
    let ho = holdout_sansio_tasks();
    for (_, _, up, _) in &param {
        for h in &ho { assert!(!up.contains(h.struct_name), "holdout leak: {}", h.struct_name); }
    }
}

#[test]
fn export_x45_train_is_matched_z3_verified_zero_overlap_and_within_seq_cap() {
    let dir = temp_dir("train");
    let m = export_x45_train(&dir).expect("export_x45_train");
    assert_eq!(m.total_roots, 1792);
    assert_eq!(m.sansio_train_examples, 256);
    assert!(m.max_est_tokens <= 960, "max_est_tokens={} > 960", m.max_est_tokens);
    assert!(m.max_char_len <= 3400, "max_char_len={} > 3400", m.max_char_len);
    assert_eq!(m.overlap_audit.id_overlap_dev, 0);
    assert_eq!(m.overlap_audit.id_overlap_confirm, 0);
    assert_eq!(m.overlap_audit.prose_overlap_dev, 0);
    assert_eq!(m.overlap_audit.prose_overlap_confirm, 0);
    assert_eq!(m.overlap_audit.sansio_holdout_overlap, 0);
    assert_eq!(m.fit128_overlap_audit.train_count, 128);
    assert_eq!(m.fit128_overlap_audit.prose_overlap_trainholdout128, 0);

    let sir_ds: X45TrainDataset = serde_json::from_str(&fs::read_to_string(&m.compact_sir_path).unwrap()).unwrap();
    let fit_ds: X45TrainDataset = serde_json::from_str(&fs::read_to_string(&m.fit128_compact_sir_path).unwrap()).unwrap();
    assert_eq!(sir_ds.accept_examples.len(), 1792);
    assert_eq!(fit_ds.accept_examples.len(), 128);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn export_x45_eval_passes_100pct_544_worlds_24_sansio_and_exports_20_files() {
    let dir = temp_dir("eval");
    let m = export_x45_eval(&dir).expect("export_x45_eval");
    assert_eq!(m.prompts_paths.len(), 20);
    let rcpt: leonardo_lexical::x45_study::X45StudySanityReceipt =
        serde_json::from_str(&fs::read_to_string(dir.join("sanity_receipt.json")).unwrap()).unwrap();
    assert!(rcpt.passed && rcpt.total_worlds == 544 && rcpt.sansio_gold_passed == 24);
    for (k, p) in &m.prompts_paths {
        let raw = fs::read_to_string(p).unwrap();
        assert!(!raw.contains("\"gold\"") && !raw.contains("\"stratum\""), "leak in {k}");
        let doc: X45StudyPromptsDoc = serde_json::from_str(&raw).unwrap();
        assert_eq!(doc.schema, "violet-x45-study-prompts-v1");
        assert!(!doc.cases.is_empty());
        for c in &doc.cases {
            assert!(doc.system_prompts.contains_key(&c.domain) && doc.schemas.contains_key(&c.domain));
        }
    }
    let tf = generate_train_fit128_worlds();
    let th = generate_train_holdout128_worlds();
    assert_eq!((tf.len(), th.len()), (128, 128));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn score_x45_study_tracks_uncensored_compact_sir_and_live_sansio() {
    let runs = temp_dir("score");
    let tf = generate_train_fit128_worlds();
    let mk = |cid: &str, model: &str, mode: &str, raw: String, lat: f64| FrozenDraft {
        cluster_id: cid.into(), model_id: model.into(), decoding_mode: mode.into(),
        raw_output: raw, latency_ms: lat, prompt_tokens: None, completion_tokens: None, error: None, ticks: None,
    };
    let write_slot = |slot: &str, rep: &str, fname: &str, drafts: Vec<FrozenDraft>| {
        let d = runs.join(slot);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("receipt.json"), json!({"representation": rep}).to_string()).unwrap();
        fs::write(d.join(fname), serde_json::to_string_pretty(&json!({"drafts": drafts})).unwrap()).unwrap();
    };

    let (mut d_dnf, mut d_sir) = (Vec::new(), Vec::new());
    for (i, w) in tf.iter().enumerate() {
        let g_dnf = serialize_direct_dnf_wire(&w.gold_direct_dnf).unwrap();
        let g_sir = serde_json::to_string(&CompactSirProposal::from_surface_wire(&w.gold_wire)).unwrap();
        d_dnf.push(mk(&w.cluster_id, "x45-sft1-dnf", "constrained", if i % 4 == 0 { r#"{"status":"abstain_ambiguous","precondition":[],"rule_dnf":[]}"#.into() } else { g_dnf }, 50.0));
        d_sir.push(mk(&w.cluster_id, "x45-wsp-sir", "constrained", g_sir, if i < 2 { 3000.0 } else { 40.0 }));
    }
    write_slot("x45-study-trainfit-x45-sft1-dnf", "direct_dnf", "drafts_x45-sft1-dnf_trainfit_hybrid.json", d_dnf);
    write_slot("x45-study-trainfit-x45-wsp-sir", "compact_sir", "drafts_x45-wsp-sir_trainfit_hybrid.json", d_sir);

    let out_tf = runs.join("eval-tf");
    let rep: X45StudyReport = score_x45_study(&runs, X45ScoreSplit::Trainfit, 2_500, &out_tf).expect("score tf");
    let wsp = &rep.arm_summaries["x45-wsp-sir/hybrid"];
    assert_eq!(wsp.joint_successes, 126);
    assert_eq!(wsp.uncensored_ok, 128);
    assert_eq!(wsp.timeouts, 2);
    assert!(!rep.contrasts.is_empty());

    let ho = holdout_sansio_tasks();
    let mut d_sio = Vec::new();
    for (i, t) in ho.iter().enumerate() {
        let raw = if i == 0 { "pub fn step(&mut self, _s: BufSignal) -> BufOut { let _ = std::io::stdout(); BufOut::Ready }".into() } else { t.gold_fn.into() };
        d_sio.push(mk(t.task_id, "x45-wsp-sir", "free", raw, 80.0));
    }
    write_slot("x45-study-sansio-holdout-x45-wsp-sir", "compact_sir", "drafts_x45-wsp-sir_sansio_holdout.json", d_sio);
    let out_sio = runs.join("eval-sio");
    let rep_sio = score_x45_study(&runs, X45ScoreSplit::SansioHoldout, 2_500, &out_sio).expect("score sansio");
    let s_arm = &rep_sio.arm_summaries["x45-wsp-sir"];
    assert_eq!(s_arm.joint_successes, 11);
    assert_eq!(s_arm.pure_sansio_count, 11);
    let _ = fs::remove_dir_all(&runs);
}
