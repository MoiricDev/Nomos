//! Study X-46 pre-flight tests in `leonardo-lexical`:
//! 1. Boolean ordering sort rejection in `surface_ir/lower.rs`
//! 2. `H46a + unsat` `LLGuidance` 1.9.1 parity (byte + Qwen2.5 BPE tok_env) & Z3 equivalence
//! 3. `eval_export` 1-turn/multi-turn prompt-envelope parity
//! 4. `SansIO-Bench-48` (`48/48` `rustc` gold passes + zero overlap with `X-45`)
//! 5. `Split::Train` experience harvester zero-overlap end-to-end check
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use leonardo_core::FrameVersion;
use leonardo_lexical::cir::CmpOp;
use leonardo_lexical::grammar_parity::load_hf_tok_env;
use leonardo_lexical::surface_ir::{
    H46aProposal, LowerOutcome, SurfaceAtom, SurfaceExpr, SurfaceIrProposal,
    h46a_json_schema_for_descriptor, lower_to_core_cir, parse_h46a_proposal,
};
use leonardo_lexical::x44_study::{ARCHETYPE_NAMES, ArchetypeParams, StudyDomain, build_archetype};
use leonardo_lexical::x45_study::{X45StudyPromptsDoc, export_x45_eval};
use leonardo_lexical::x46_barb::{
    audit_bench48_zero_overlap, harvest_barb_experiences, verify_bench48_gold_offline,
};
use leonardo_verify::z3_pool::Z3Session;
use llguidance::api::TopLevelGrammar;
use llguidance::toktrie::{TokEnv, TokRxInfo, TokTrie, TokenId, TokenizerEnv};
use llguidance::{Constraint, ParserFactory};

struct ByteTokEnv {
    trie: TokTrie,
}

impl TokenizerEnv for ByteTokEnv {
    fn tok_trie(&self) -> &TokTrie {
        &self.trie
    }
    fn tokenize_bytes(&self, s: &[u8]) -> Vec<TokenId> {
        self.trie.greedy_tokenize(s)
    }
    fn tokenize_bytes_special(&self, s: &[u8]) -> Vec<TokenId> {
        self.trie.greedy_tokenize(s)
    }
}

fn byte_tok_env() -> TokEnv {
    let mut words: Vec<Vec<u8>> = (0u8..=255).map(|b| vec![b]).collect();
    let eos = words.len() as u32;
    words.push(Vec::new());
    let info = TokRxInfo::new(words.len() as u32, eos);
    Arc::new(ByteTokEnv {
        trie: TokTrie::from(&info, &words),
    })
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("violet-x46-lex-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn assert_llg_accepts(factory: &ParserFactory, g: &TopLevelGrammar, tok_env: &TokEnv, text: &str) {
    let parser = factory.create_parser(g.clone()).expect("compile llguidance grammar");
    let mut c = Constraint::new(parser);
    for tok in tok_env.tokenize_bytes(text.as_bytes()) {
        let step = c.compute_mask().expect("compute_mask");
        assert!(
            step.sample_mask.as_ref().is_some_and(|m| m.is_allowed(tok)),
            "llguidance rejected valid token `{tok}` in: {text}"
        );
        let _ = c.commit_token(Some(tok)).expect("commit_token");
    }
    let end = c.compute_mask().expect("final mask");
    assert!(
        end.is_stop()
            || end
                .sample_mask
                .as_ref()
                .is_some_and(|m| m.is_allowed(tok_env.tok_trie().eos_token())),
        "llguidance failed to allow stop/EOS after: {text}"
    );
}

#[test]
fn lower_rejects_boolean_ordering_comparators_before_dnf() {
    let desc = StudyDomain::AccessControl.descriptor();
    let digest = desc.digest_hex();
    for bad_op in [CmpOp::Lt, CmpOp::Le, CmpOp::Gt, CmpOp::Ge] {
        let sir = SurfaceIrProposal::ground(
            None,
            SurfaceExpr::Atom {
                atom: SurfaceAtom::var_cmp("mfa", bad_op, 1),
            },
            Some(digest.clone()),
        );
        assert!(
            matches!(lower_to_core_cir(&sir, &desc), LowerOutcome::OutOfContractSortError { .. }),
            "expected OutOfContractSortError for mfa {:?} 1",
            bad_op
        );
    }
    let bad_val = SurfaceIrProposal::ground(
        None,
        SurfaceExpr::Atom {
            atom: SurfaceAtom::var_cmp("verified", CmpOp::Eq, 2),
        },
        Some(digest.clone()),
    );
    assert!(matches!(
        lower_to_core_cir(&bad_val, &desc),
        LowerOutcome::OutOfContractSortError { .. }
    ));

    let good = SurfaceIrProposal::ground(
        None,
        SurfaceExpr::Atom {
            atom: SurfaceAtom::var_cmp("verified", CmpOp::Eq, 1),
        },
        Some(digest),
    );
    assert!(matches!(lower_to_core_cir(&good, &desc), LowerOutcome::Lowered(_)));
}

#[test]
fn h46a_llguidance_schema_accepts_all_archetypes_rejects_bool_sort_and_verifies_z3() {
    let mut tok_envs: Vec<TokEnv> = vec![byte_tok_env()];
    let qwen_tok = Path::new("/data/violet/models/qwen2.5-coder-1.5b-instruct-q4_k_m/tokenizer.json");
    if qwen_tok.exists() {
        let (env, _, _) = load_hf_tok_env(qwen_tok).expect("load qwen tokenizer env");
        tok_envs.push(env);
    }

    for tok_env in &tok_envs {
        let factory = ParserFactory::new_simple(tok_env).expect("ParserFactory");
        for domain in StudyDomain::ALL {
            let desc = domain.descriptor();
            let schema = h46a_json_schema_for_descriptor(&desc);
            let schema_str = serde_json::to_string(&schema).unwrap();
            assert!(!schema_str.contains("$ref"), "no $ref allowed in H46a schema");
            assert!(!schema_str.contains("prefixItems"), "no prefixItems allowed");
            let g = TopLevelGrammar::from_json_schema(schema);

            for ctrl in [H46aProposal::unsat(), H46aProposal::contradiction(), H46aProposal::abstain()] {
                let s = serde_json::to_string(&ctrl).unwrap();
                assert_llg_accepts(&factory, &g, tok_env, &s);
                let parsed = parse_h46a_proposal(&s).expect("parse H46a control");
                assert_eq!(parsed.to_smt2_checked(&desc).unwrap(), "false");
            }

            let mut z3 = Z3Session::verify_default(desc.smt_vars(), desc.domain_smt2()).expect("z3");
            for (arch_idx, _name) in ARCHETYPE_NAMES.iter().enumerate() {
                let inst = build_archetype(ArchetypeParams {
                    domain,
                    arch_idx,
                    variant: 1,
                    t0: 2,
                    t1: 40,
                    t2: 50,
                    t3: 60,
                    use_synonyms: false,
                    tag: "H46A",
                });
                let h46a = H46aProposal::from_surface_wire(&inst.wire);
                let s = serde_json::to_string(&h46a).unwrap();
                assert_llg_accepts(&factory, &g, tok_env, &s);
                let sir = parse_h46a_proposal(&s).unwrap().to_surface_ir(&desc).unwrap();
                let LowerOutcome::Lowered(lowered) = lower_to_core_cir(&sir, &desc) else {
                    panic!("H46a lower failed for {}", domain.frame_id());
                };
                assert_eq!(lowered.descriptor_proposal, inst.direct_dnf);
                let spec = leonardo_lexical::cir::DescriptorProposal::build_diff_smt_spec(
                    &lowered.descriptor_proposal,
                    &inst.direct_dnf,
                    &desc,
                )
                .unwrap();
                let (rep, _, _) = z3
                    .verify_diff_with_models(
                        FrameVersion::v1(1),
                        (sir.content_digest(), sir.content_digest()),
                        &spec,
                        |u| desc.eval_domain(u),
                        |u| lowered.descriptor_proposal.eval_spec(&desc, u).unwrap_or(false),
                        |u| inst.direct_dnf.eval_spec(&desc, u).unwrap_or(false),
                    )
                    .unwrap();
                assert_eq!(rep.diff_class, leonardo_core::DiffClass::Equivalent);
            }

            let bool_name = desc
                .variables
                .iter()
                .find(|v| v.is_bool())
                .expect("bool var")
                .name
                .clone();
            let bad_bool = format!(r#"{{"s":"sat","o":"&","b":[{{"j":"&","a":["{bool_name}<1"]}}]}}"#);
            let parser = factory.create_parser(g.clone()).unwrap();
            let mut c = Constraint::new(parser);
            let tokens = tok_env.tokenize_bytes(bad_bool.as_bytes());
            let mut rejected = false;
            for tok in tokens {
                let step = c.compute_mask().unwrap();
                if step.sample_mask.as_ref().is_some_and(|m| m.is_allowed(tok)) {
                    if c.commit_token(Some(tok)).is_err() {
                        rejected = true;
                        break;
                    }
                } else {
                    rejected = true;
                    break;
                }
            }
            assert!(rejected, "schema must reject Bool `<` comparator: {bad_bool}");
        }
    }
}

#[test]
fn eval_export_unified_prompt_envelope_parity() {
    let dir = temp_dir("eval-parity");
    let manifest = export_x45_eval(&dir).expect("export_x45_eval");
    assert_eq!(manifest.prompts_paths.len(), 20);
    let dnf_doc: X45StudyPromptsDoc = serde_json::from_str(
        &fs::read_to_string(dir.join("prompts_legacy_confirm_direct_dnf.json")).unwrap(),
    )
    .unwrap();
    let sir_doc: X45StudyPromptsDoc = serde_json::from_str(
        &fs::read_to_string(dir.join("prompts_legacy_confirm_compact_sir.json")).unwrap(),
    )
    .unwrap();
    for (d, s) in dnf_doc.cases.iter().zip(sir_doc.cases.iter()) {
        assert!(d.user_prompt.starts_with("[TRUSTED spec_root]"));
        assert!(s.user_prompt.starts_with("[TRUSTED spec_root]"));
        assert!(d.user_prompt.contains("Frame: access_control_v1"));
        assert!(s.user_prompt.contains("Frame: access_control_v1"));
        assert_eq!(
            d.user_prompt.split("\nExtract authoritative").next(),
            s.user_prompt.split("\nExtract authoritative").next(),
            "unified envelope mismatch on {}",
            d.cluster_id
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sansio_bench48_zero_overlap_and_48_of_48_rustc_gold_pass() {
    let overlap = audit_bench48_zero_overlap().expect("Bench-48 overlap audit");
    assert_eq!(overlap.total_tasks, 48);
    assert_eq!(overlap.unique_task_ids, 48);
    assert_eq!(overlap.overlap_x45_sansio_id, 0);
    assert_eq!(overlap.overlap_x45_tr_c_5gram, 0);

    let gold = verify_bench48_gold_offline(4_000).expect("Bench-48 gold rustc verify");
    assert_eq!(gold.total_tasks, 48);
    assert_eq!(gold.compiled, 48);
    assert_eq!(gold.pure_sansio, 48);
    assert_eq!(gold.passed, 48);
}

#[test]
fn experience_harvester_crate_and_zero_overlap_smoke() {
    let dir = temp_dir("harvest-smoke");
    let data_root = Path::new("/data/violet");
    let manifest = harvest_barb_experiences(
        data_root.exists().then_some(data_root),
        &dir,
        false,
    )
    .expect("harvest_barb_experiences");
    assert!(manifest.overlap_audit.all_zero);
    assert!(manifest.total_records >= 8_000, "unexpectedly small harvest: {}", manifest.total_records);
    assert!(dir.join("train_experiences_v0.jsonl").exists());
    assert!(dir.join("manifest.json").exists());
    assert!(dir.join("README.md").exists());
    let _ = fs::remove_dir_all(&dir);
}
