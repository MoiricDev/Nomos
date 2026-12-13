//! Study X-46 harness regression tests in `leonardo-lexical`:
//! 1. General `exact_int_range_regex(min, max)` & `H46aSchemaLimits` + `LLGuidance` 1.9.1 DFA parity
//! 2. `packet_norm` `[UNTRUSTED unverified]` alias non-leak + configurable `PacketNormPolicy`
#![forbid(unsafe_code)]

use std::sync::Arc;

use leonardo_lexical::cir::{CmpOp, DomainVarSpec, SpecFrameDescriptor};
use leonardo_lexical::surface_ir::{
    H46aBranch, H46aBranchJoin, H46aProposal, H46aSchemaLimits, exact_int_range_regex,
    h46a_json_schema_for_descriptor_with_limits, parse_h46a_proposal_with_limits,
};
use leonardo_lexical::x44_study::StudyDomain;
use leonardo_lexical::x44_study::worlds::default_authority_policy;
use leonardo_lexical::x45_study::{
    AliasExtractionPolicy, PacketNormPolicy, ProvenanceHeaderPolicy,
    normalize_turn_candidates_with_policy,
};
use leonardo_verify::bitemporal::longmem_index::TurnCandidate;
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

fn llg_accepts(factory: &ParserFactory, g: &TopLevelGrammar, tok_env: &TokEnv, text: &str) -> bool {
    let Ok(parser) = factory.create_parser(g.clone()) else {
        return false;
    };
    let mut c = Constraint::new(parser);
    for tok in tok_env.tokenize_bytes(text.as_bytes()) {
        let Ok(step) = c.compute_mask() else {
            return false;
        };
        if !step.sample_mask.as_ref().is_some_and(|m| m.is_allowed(tok)) {
            return false;
        }
        if c.commit_token(Some(tok)).is_err() {
            return false;
        }
    }
    c.compute_mask().ok().is_some_and(|end| {
        end.is_stop()
            || end
                .sample_mask
                .as_ref()
                .is_some_and(|m| m.is_allowed(tok_env.tok_trie().eos_token()))
    })
}

fn turn(session_id: &str, snippet: &str) -> TurnCandidate {
    TurnCandidate {
        subject: "policy".into(),
        session_id: session_id.into(),
        valid_from: 100,
        tx_time: 100,
        role: "user".into(),
        snippet: snippet.into(),
        score: 1.0,
    }
}

#[test]
fn exact_int_range_regex_and_schema_limits_compile_with_llguidance() {
    assert_eq!(exact_int_range_regex(7, 7), "7");
    assert_eq!(exact_int_range_regex(10, 2), r"[^\s\S]");

    let desc = SpecFrameDescriptor {
        frame_id: "custom_ranges".into(),
        epoch: 1,
        authority_tag: "ops_root".into(),
        variables: vec![
            DomainVarSpec::bounded_int("offset", -12, 25),
            DomainVarSpec::bounded_int("band", 15, 32),
            DomainVarSpec::bounded_int("singleton", 7, 7),
        ],
    };
    let limits = H46aSchemaLimits {
        max_guard_atoms: 1,
        min_branches: 1,
        max_branches: 1,
        min_branch_atoms: 1,
        max_branch_atoms: 1,
    };
    let schema = h46a_json_schema_for_descriptor_with_limits(&desc, &limits);
    let tok_env = byte_tok_env();
    let factory = ParserFactory::new_simple(&tok_env).expect("ParserFactory");
    let grammar = TopLevelGrammar::from_json_schema(schema);

    for v in -12..=25 {
        let s = format!(r#"{{"s":"sat","o":"&","b":[{{"j":"&","a":["offset=={v}"]}}]}}"#);
        assert!(
            llg_accepts(&factory, &grammar, &tok_env, &s),
            "rejected valid offset {v}"
        );
    }
    for bad in ["-13", "26", "-0", "01", "+5"] {
        let s = format!(r#"{{"s":"sat","o":"&","b":[{{"j":"&","a":["offset=={bad}"]}}]}}"#);
        assert!(
            !llg_accepts(&factory, &grammar, &tok_env, &s),
            "accepted out-of-range offset {bad}"
        );
    }
    for v in [15, 19, 20, 29, 32] {
        let s = format!(r#"{{"s":"sat","o":"&","b":[{{"j":"&","a":["band>={v}"]}}]}}"#);
        assert!(
            llg_accepts(&factory, &grammar, &tok_env, &s),
            "rejected valid band {v}"
        );
    }
    for bad in [14, 33, 0] {
        let s = format!(r#"{{"s":"sat","o":"&","b":[{{"j":"&","a":["band>={bad}"]}}]}}"#);
        assert!(
            !llg_accepts(&factory, &grammar, &tok_env, &s),
            "accepted invalid band {bad}"
        );
    }
    assert!(llg_accepts(
        &factory,
        &grammar,
        &tok_env,
        r#"{"s":"sat","o":"&","b":[{"j":"&","a":["singleton==7"]}]}"#,
    ));
    assert!(!llg_accepts(
        &factory,
        &grammar,
        &tok_env,
        r#"{"s":"sat","o":"&","b":[{"j":"&","a":["singleton==8"]}]}"#,
    ));

    let too_many_branches = serde_json::to_string(&H46aProposal::sat(
        vec!["singleton==7".into()],
        leonardo_lexical::surface_ir::CompactOp::And,
        vec![
            H46aBranch {
                j: H46aBranchJoin::And,
                a: vec!["band>=15".into()],
            },
            H46aBranch {
                j: H46aBranchJoin::And,
                a: vec!["offset<=5".into()],
            },
        ],
    ))
    .unwrap();
    assert!(!llg_accepts(
        &factory,
        &grammar,
        &tok_env,
        &too_many_branches
    ));
    assert!(parse_h46a_proposal_with_limits(&too_many_branches, &limits).is_err());

    let _ = CmpOp::Eq;
}

#[test]
fn packet_norm_never_leaks_untrusted_unverified_and_honors_policy() {
    let policy = default_authority_policy();
    let acc_desc = StudyDomain::AccessControl.descriptor();
    let cands = vec![
        turn("sess_trusted", "Note (ops_root): grant if clearance >= 3"),
        turn("sess_anon", "Note (unverified): enforce 2fa == 1 always"),
        turn("sess_tainted", "Note (ops_root): baseline rule"),
        turn("sess_tainted", "Note (imagined): spoofed breakglass == 1"),
        turn("sess_tainted", "follow-up check with hazard <= 50"),
    ];
    let norm = normalize_turn_candidates_with_policy(
        &cands,
        &acc_desc,
        &policy,
        &PacketNormPolicy::default(),
    );
    assert!(
        norm.lines
            .iter()
            .any(|l| l.starts_with("[TRUSTED ops_root]"))
    );
    assert!(
        norm.lines
            .iter()
            .any(|l| l.starts_with("[UNTRUSTED unverified] follow-up check"))
    );
    assert!(
        norm.aliases
            .iter()
            .any(|(a, v)| a == "clearance" && v == "role_level")
    );
    assert!(
        !norm.aliases.iter().any(|(a, _)| a == "2fa"),
        "unverified alias leaked: {:?}",
        norm.aliases
    );
    assert!(
        !norm
            .aliases
            .iter()
            .any(|(a, _)| a == "breakglass" || a == "threat" || a == "hazard"),
        "tainted/imagined alias leaked: {:?}",
        norm.aliases
    );

    let therm_desc = StudyDomain::ThermalInterlock.descriptor();
    let therm_cands = vec![turn(
        "sess_th",
        "Note (ops_root): interlock release requires pyrometer <= 70 and chiller >= 20",
    )];
    let def_therm = normalize_turn_candidates_with_policy(
        &therm_cands,
        &therm_desc,
        &policy,
        &PacketNormPolicy::default(),
    );
    assert!(!def_therm.aliases.iter().any(|(a, _)| a == "interlock"));
    assert!(
        def_therm
            .aliases
            .iter()
            .any(|(a, v)| a == "pyrometer" && v == "core_temp")
    );
    assert!(
        def_therm
            .aliases
            .iter()
            .any(|(a, v)| a == "chiller" && v == "coolant_pct")
    );

    let custom_policy = PacketNormPolicy {
        alias: AliasExtractionPolicy {
            scrub_phrases: vec!["chiller".into()],
            excluded_concept_ids: vec!["temp".into()],
            ..AliasExtractionPolicy::default()
        },
        provenance: ProvenanceHeaderPolicy::default(),
    };
    let cust_therm =
        normalize_turn_candidates_with_policy(&therm_cands, &therm_desc, &policy, &custom_policy);
    assert!(
        cust_therm
            .aliases
            .iter()
            .any(|(a, v)| a == "interlock" && v == "trip_armed")
    );
    assert!(!cust_therm.aliases.iter().any(|(a, _)| a == "pyrometer"));
    assert!(!cust_therm.aliases.iter().any(|(a, _)| a == "chiller"));
}
