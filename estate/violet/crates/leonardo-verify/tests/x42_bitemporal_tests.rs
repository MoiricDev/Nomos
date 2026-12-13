//! Adversarial verification suite for Study X-42 two-clock `(I_V x I_T)` support & KV engines.
#![forbid(unsafe_code)]

use std::fs;

use leonardo_verify::VerifyError;
use leonardo_verify::bitemporal::benchmark::{CohortSplit, default_authority_policy};
use leonardo_verify::bitemporal::benchmark_dag::verify_12_barrier_and_foundation_parity;
use leonardo_verify::bitemporal::engine::TwoClockStore;
use leonardo_verify::bitemporal::eval::evaluate_split;
use leonardo_verify::bitemporal::kv_journal::BitemporalKvJournal;
use leonardo_verify::bitemporal::longmem::check_relative_order_against_expected;
use leonardo_verify::bitemporal::longmem_index::{
    MAX_SNIPPET_BYTES, NormItem, RawTurn, SnippetMode, SourceItem, align_session_ids,
    answer_span_present, parse_longmem_datetime, rank_top_turns,
};
use leonardo_verify::bitemporal::persistent_index::{
    DEFAULT_CANDIDATE_SESSIONS, PersistentLexicalIndex,
};
use leonardo_verify::bitemporal::types::{
    AdmissionOutcome, DEFAULT_ENCODER_HASH, EpistemicStatus, EventKind, MAX_DURABLE_STATE_BYTES,
    MAX_VISIBLE_READ_BYTES, MemoryEvent, MemoryQuery, QueryKind,
};

#[allow(clippy::too_many_arguments)]
fn ev_fact(id: &str, aid: &str, rel: &str, subj: &str, val: &str, vf: i64, tx: i64, st: EpistemicStatus, auth: &str, enc: &str) -> MemoryEvent {
    MemoryEvent {
        event_id: id.into(),
        tx_time: tx,
        kind: EventKind::AssertFact {
            assertion_id: aid.into(), relation: rel.into(), subject: subj.into(), value: val.into(),
            valid_from: vf, valid_to: None, status: st, authority_key: auth.into(),
            evidence_ref: id.into(), encoder_hash: enc.into(),
        },
    }
}

fn ev_grp(eid: &str, vid: &str, gid: &str, tid: &str, prems: Vec<&str>, vf: i64, tx: i64) -> MemoryEvent {
    MemoryEvent {
        event_id: eid.into(),
        tx_time: tx,
        kind: EventKind::AddSupportGroup {
            version_id: vid.into(), group_id: gid.into(), target_id: tid.into(), rationale: "test".into(),
            premises: prems.into_iter().map(str::to_string).collect(), valid_from: vf, valid_to: None,
            status: EpistemicStatus::Observed, authority_key: "policy_engine".into(),
        },
    }
}

#[test]
fn test_12_and_20_barrier_sql_rust_temporal_parity_and_empty_foundations() {
    let (b12_ok, fnd_ok) = verify_12_barrier_and_foundation_parity().expect("12-barrier parity");
    assert!(b12_ok);
    assert!(fnd_ok);

    let policy = default_authority_policy();
    let mut store = TwoClockStore::open_in_memory().expect("open");
    for root in ["seed20", "lbranch", "rbranch"] {
        store.apply_event(&ev_grp(&format!("e-{root}"), &format!("v-{root}"), &format!("g-{root}"), root, vec![], 1, 1), &policy).unwrap();
    }
    for d in 1..=20usize {
        let prev = if d == 1 { "seed20".into() } else { format!("b20_{}", d - 1) };
        let node = format!("b20_{d}");
        store.apply_event(&ev_grp(&format!("e20l-{d}"), &format!("v20l-{d}"), &format!("g20l-{d}"), &node, vec![&prev, "lbranch"], 1, 1), &policy).unwrap();
        store.apply_event(&ev_grp(&format!("e20r-{d}"), &format!("v20r-{d}"), &format!("g20r-{d}"), &node, vec![&prev, "rbranch"], 1, 1), &policy).unwrap();
    }
    store.apply_event(&MemoryEvent {
        event_id: "w-seed20".into(), tx_time: 10,
        kind: EventKind::WithdrawNode {
            version_id: "vw-seed20".into(), node_id: "seed20".into(), reason: "revoked".into(),
            valid_from: 5, valid_to: None, authority_key: "auditor".into(),
        },
    }, &policy).unwrap();

    for (v, t, expected) in [(3, 5, true), (7, 8, true), (7, 12, false)] {
        let rust = store.live_ids_as_of(v, t).expect("rust closure");
        let sql = store.sql_live_ids_as_of(v, t).expect("sql closure");
        assert_eq!(rust, sql);
        assert_eq!(rust.contains("b20_20"), expected);
    }
}

#[test]
fn test_support_cycle_rejected_explicitly() {
    let policy = default_authority_policy();
    let mut store = TwoClockStore::open_in_memory().unwrap();
    store.apply_event(&ev_grp("e1", "v1", "g1", "cyc_a", vec!["cyc_b"], 1, 1), &policy).unwrap();
    store.apply_event(&ev_grp("e2", "v2", "g2", "cyc_b", vec!["cyc_a"], 1, 1), &policy).unwrap();
    let err = store.live_ids_as_of(2, 2).expect_err("must reject cyclic support");
    assert!(matches!(err, VerifyError::Violation(_)));
}

#[test]
fn test_backdated_no_future_leak_restart_duplicate_recompute_and_drift() {
    let policy = default_authority_policy();
    let db_path = std::env::temp_dir().join("x42_test_restart_parity.sqlite3");
    let _ = fs::remove_file(&db_path);

    let events = vec![
        ev_fact("e1", "a1", "door_state", "vault", "locked", 1, 2, EpistemicStatus::Observed, "badge_reader", DEFAULT_ENCODER_HASH),
        ev_grp("e1g", "vg1", "ga1", "a1", vec![], 1, 2),
        ev_fact("e_img", "a_img", "door_state", "vault", "unlocked_hyp", 1, 4, EpistemicStatus::Imagined, "badge_reader", DEFAULT_ENCODER_HASH),
        ev_fact("e_rum", "a_rum", "door_state", "vault", "compromised", 1, 5, EpistemicStatus::Observed, "untrusted_peer", DEFAULT_ENCODER_HASH),
        MemoryEvent {
            event_id: "e_corr".into(), tx_time: 10,
            kind: EventKind::CorrectFact {
                target_assertion_id: "a1".into(), new_version_id: "a1_v2".into(),
                relation: "door_state".into(), subject: "vault".into(), value: "maintenance".into(),
                valid_from: 1, valid_to: Some(8), status: EpistemicStatus::Observed,
                authority_key: "auditor".into(), evidence_ref: "c10".into(), encoder_hash: "enc-rotated-v9".into(),
            },
        },
    ];

    let mut store = TwoClockStore::open(&db_path).unwrap();
    let mut kv = BitemporalKvJournal::new();
    for ev in &events {
        store.apply_event(ev, &policy).unwrap();
        kv.apply_event(ev, &policy).unwrap();
    }
    assert_eq!(store.quarantine_count().unwrap(), 2);
    assert_eq!(kv.quarantine_count(), 2);
    assert_eq!(store.apply_event(&events[0], &policy).unwrap(), AdmissionOutcome::DuplicateIgnored);

    let snap = store.snapshot().unwrap();
    assert_eq!(TwoClockStore::recompute_from_log(&events, &policy).unwrap().snapshot().unwrap(), snap);
    drop(store);
    let reopened = TwoClockStore::open(&db_path).unwrap();
    assert_eq!(reopened.snapshot().unwrap(), snap);

    let q_before = MemoryQuery { kind: QueryKind::AsOfValue, relation: "door_state".into(), subject: "vault".into(), target_id: None, as_of_v: 3, as_of_t: 8, include_imagined: false, question_date: Some(8) };
    let q_after = MemoryQuery { as_of_t: 12, question_date: Some(12), ..q_before.clone() };
    assert_eq!(reopened.query(&q_before).unwrap().value.as_deref(), Some("locked"));
    assert_eq!(kv.query(&q_before).unwrap().value.as_deref(), Some("locked"));
    assert_eq!(reopened.query(&q_after).unwrap().value.as_deref(), Some("maintenance"));
    assert_eq!(kv.query(&q_after).unwrap().value.as_deref(), Some("maintenance"));

    let _ = fs::remove_file(&db_path);
    let _ = fs::remove_file(db_path.with_extension("sqlite3-wal"));
    let _ = fs::remove_file(db_path.with_extension("sqlite3-shm"));
}

#[test]
fn test_budget_cap_abstains_cleanly_and_dev_cohort_passes() {
    let policy = default_authority_policy();
    let huge = "X".repeat(MAX_VISIBLE_READ_BYTES + 256);
    let mut store = TwoClockStore::open_in_memory().unwrap();
    store.apply_event(&ev_fact("eh", "ah", "blob", "k", &huge, 1, 1, EpistemicStatus::Observed, "auditor", DEFAULT_ENCODER_HASH), &policy).unwrap();
    store.apply_event(&ev_grp("ehg", "vhg", "ghg", "ah", vec![], 1, 1), &policy).unwrap();
    let ans = store.query(&MemoryQuery { kind: QueryKind::CurrentValue, relation: "blob".into(), subject: "k".into(), target_id: None, as_of_v: 2, as_of_t: 2, include_imagined: false, question_date: Some(2) }).unwrap();
    assert!(ans.abstained);
    assert!(ans.value.is_none());
    assert!(ans.visible_read_bytes > MAX_VISIBLE_READ_BYTES);

    let tmp_dir = std::env::temp_dir().join("x42_dev_unit_eval");
    let report = evaluate_split(CohortSplit::Dev, &tmp_dir).expect("dev eval");
    let _ = fs::remove_dir_all(&tmp_dir);
    assert!(report.barrier12_sql_parity_ok);
    assert!(report.empty_vs_zero_group_parity_ok);
    for ep in &report.endpoints {
        assert_eq!(ep.parity_failures, 0);
        assert_eq!(ep.budget_violations, 0);
        assert!(ep.graph_max_read_bytes <= MAX_VISIBLE_READ_BYTES);
        assert!(ep.graph_max_durable_bytes <= MAX_DURABLE_STATE_BYTES);
        assert_eq!(ep.graph_control_correct, ep.control_n);
    }
}

fn raw_turn(role: &str, content: &str) -> RawTurn { RawTurn { role: role.into(), content: content.into() } }

fn make_source(sessions: &[(&str, &str, Vec<RawTurn>)], q: &str, qdate: &str) -> SourceItem {
    SourceItem {
        question: q.into(), question_type: "temporal-reasoning".into(), question_date: qdate.into(),
        answer: serde_json::Value::String("python webinar".into()),
        answer_session_ids: vec![sessions[0].0.into(), sessions[1].0.into()],
        haystack_session_ids: sessions.iter().map(|s| s.0.to_string()).collect(),
        haystack_dates: sessions.iter().map(|s| s.1.to_string()).collect(),
        haystack_sessions: sessions.iter().map(|s| s.2.clone()).collect(),
    }
}

fn make_norm(id: &str, q: &str, sessions: &[(&str, Vec<RawTurn>)], carried: Vec<String>) -> NormItem {
    NormItem {
        question_id: id.into(), question: q.into(),
        haystack_dates: sessions.iter().map(|s| s.0.to_string()).collect(),
        haystack_sessions: sessions.iter().map(|s| s.1.clone()).collect(),
        haystack_session_ids: carried,
    }
}

#[test]
fn test_session_alignment_permutation_invariance_and_carried_ids() {
    let base = [
        ("sid_alpha", "2023/05/10 (Wed) 09:00", vec![raw_turn("user", "booked alpha flight")]),
        ("sid_beta", "2023/05/12 (Fri) 11:30", vec![raw_turn("user", "attended beta workshop")]),
        ("sid_gamma", "2023/05/14 (Sun) 16:45", vec![raw_turn("user", "finished gamma marathon")]),
        ("sid_delta", "2023/05/18 (Thu) 20:15", vec![raw_turn("user", "adopted delta kitten")]),
    ];
    let pairs: Vec<(&str, Vec<RawTurn>)> = base.iter().map(|s| (s.1, s.2.clone())).collect();
    let norm = make_norm("perm-001", "Which happened first?", &pairs, Vec::new());
    let expected: Vec<String> = base.iter().map(|s| s.0.to_string()).collect();

    for perm in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1], [1, 3, 0, 2]] {
        let shuffled: Vec<_> = perm.into_iter().map(|i| base[i].clone()).collect();
        let src = make_source(&shuffled, &norm.question, "2023/05/20 (Sat) 12:00");
        assert_eq!(align_session_ids(&norm, &src).expect("permutation alignment"), expected);
    }

    let mut carried = make_norm("perm-001", &norm.question, &pairs, expected.clone());
    let src_rev = make_source(&[base[3].clone(), base[2].clone(), base[1].clone(), base[0].clone()], &norm.question, "2023/05/20 (Sat) 12:00");
    assert_eq!(align_session_ids(&carried, &src_rev).expect("carried IDs"), expected);
    carried.haystack_session_ids.swap(0, 1);
    assert!(matches!(align_session_ids(&carried, &src_rev), Err(VerifyError::InvalidInput(_))));
}

#[test]
fn test_session_alignment_duplicate_timestamps_and_ambiguous_rejection() {
    let dup_ts = "2023/05/24 (Wed) 01:32";
    let t_a = raw_turn("user", "First topic: astronomy telescope mirror.");
    let t_b = raw_turn("assistant", "Second reply: parabolic grinding guide.");
    let src_distinct = make_source(
        &[("sid_order_ab", dup_ts, vec![t_a.clone(), t_b.clone()]), ("sid_order_ba", dup_ts, vec![t_b.clone(), t_a.clone()])],
        "telescope?", "2023/05/25 (Thu) 09:00",
    );
    let norm_distinct = make_norm("dup-ts-ok", "telescope?", &[(dup_ts, vec![t_b, t_a.clone()]), (dup_ts, vec![t_a.clone(), raw_turn("assistant", "Second reply: parabolic grinding guide.")])], Vec::new());
    assert_eq!(align_session_ids(&norm_distinct, &src_distinct).unwrap(), vec!["sid_order_ba", "sid_order_ab"]);

    let src_ambig = make_source(&[("sid_dup_1", dup_ts, vec![t_a.clone()]), ("sid_dup_2", dup_ts, vec![t_a.clone()])], "telescope?", "2023/05/25 (Thu) 09:00");
    let norm_ambig = make_norm("dup-ts-ambig", "telescope?", &[(dup_ts, vec![t_a.clone()]), (dup_ts, vec![t_a])], Vec::new());
    assert!(matches!(align_session_ids(&norm_ambig, &src_ambig), Err(VerifyError::InvalidInput(_))));

    let norm_unmatched = make_norm("unmatched", "telescope?", &[(dup_ts, vec![raw_turn("user", "never existed")])], Vec::new());
    assert!(matches!(align_session_ids(&norm_unmatched, &src_distinct), Err(VerifyError::InvalidInput(_))));
}

#[test]
fn test_persistent_index_wal_restart_zero_whole_scan_and_windowing() {
    let db_path = std::env::temp_dir().join("x42_v03_persistent_index_restart.sqlite3");
    for ext in ["", "sqlite3-wal", "sqlite3-shm"] {
        let p = if ext.is_empty() { db_path.clone() } else { db_path.with_extension(ext) };
        let _ = fs::remove_file(p);
    }

    let mut sessions: Vec<(String, String, Vec<RawTurn>)> = Vec::new();
    let filler = "routine weekly status check covering garden watering and grocery errands ";
    for i in 0..58usize {
        let dt = format!("2023/04/{:02} (Mon) 10:{:02}", 1 + (i % 20), i % 60);
        let turns = (0..5).map(|t| raw_turn("user", &format!("session {i} turn {t} {}", filler.repeat(4)))).collect();
        sessions.push((format!("bg_sess_{i:02}"), dt, turns));
    }
    let deep_turn = format!(
        "{} My previous charity 5K run personal best time was 27 minutes and 45 seconds before July.",
        "Weekly training calendar balances cycling, yoga, swimming, and stretching blocks. ".repeat(6)
    );
    sessions.push(("gold_5k_sess".into(), "2023/04/11 (Tue) 13:31".into(), vec![raw_turn("user", &deep_turn)]));
    sessions.push(("future_decoy_sess".into(), "2023/09/15 (Fri) 18:00".into(), vec![raw_turn("user", "secret future zeppelin telemetry beacon")]));

    let borrowed: Vec<_> = sessions.iter().map(|(id, dt, ts)| (id.clone(), dt.clone(), ts.as_slice())).collect();
    let mut idx = PersistentLexicalIndex::open(&db_path).expect("open wal index");
    let stats = idx.ingest_sessions(&borrowed, MAX_DURABLE_STATE_BYTES).expect("ingest");
    assert!(stats.durable_index_bytes <= MAX_DURABLE_STATE_BYTES);
    assert_eq!((stats.session_count, stats.turn_count), (60, 292));
    drop(idx);

    let reopened = PersistentLexicalIndex::open(&db_path).expect("reopen wal index");
    assert_eq!(reopened.stats().expect("reopened stats"), stats);

    let q_day_end = (parse_longmem_datetime("2023/08/25 (Fri) 05:19").unwrap() / 1440 + 1) * 1440;
    let q = "What was my previous personal best time for the charity 5K run?";
    let pref = reopened.query(q, Some(q_day_end), true, DEFAULT_CANDIDATE_SESSIONS, 12, SnippetMode::PrefixClip).unwrap();
    let win = reopened.query(q, Some(q_day_end), true, DEFAULT_CANDIDATE_SESSIONS, 12, SnippetMode::QueryCenteredWindow).unwrap();
    assert!(pref.metrics.durable_index_bytes <= MAX_DURABLE_STATE_BYTES);
    assert!(pref.metrics.visible_read_bytes <= MAX_VISIBLE_READ_BYTES && win.metrics.visible_read_bytes <= MAX_VISIBLE_READ_BYTES);
    assert!(pref.metrics.query_archive_turns_touched <= 30 && pref.metrics.query_index_bytes_touched < pref.metrics.durable_index_bytes);
    assert!(win.candidates.iter().all(|c| c.snippet.len() <= MAX_SNIPPET_BYTES));
    assert!(win.candidates.iter().any(|c| c.session_id == "gold_5k_sess"));

    let pref_txt = pref.candidates.iter().map(|c| c.snippet.as_str()).collect::<Vec<_>>().join("\n");
    let win_txt = win.candidates.iter().map(|c| c.snippet.as_str()).collect::<Vec<_>>().join("\n");
    assert!(!answer_span_present(&pref_txt, "27 minutes and 45 seconds"));
    assert!(answer_span_present(&win_txt, "27 minutes and 45 seconds"));

    let future_q = reopened.query("zeppelin telemetry beacon", Some(q_day_end), true, DEFAULT_CANDIDATE_SESSIONS, 12, SnippetMode::PrefixClip).unwrap();
    assert!(future_q.candidates.is_empty() && future_q.metrics.query_archive_turns_touched == 0 && future_q.metrics.query_archive_bytes_touched == 0);

    for ext in ["", "sqlite3-wal", "sqlite3-shm"] {
        let p = if ext.is_empty() { db_path.clone() } else { db_path.with_extension(ext) };
        let _ = fs::remove_file(p);
    }
}

#[test]
fn test_independent_ground_truth_temporal_ordering_under_shuffled_sessions() {
    let earlier = ("sess_earlier_event", "2023/05/24 (Wed) 16:55", vec![raw_turn("user", "I attended the Python Data webinar two months ago with my team.")]);
    let later = ("sess_later_event", "2023/05/24 (Wed) 01:32", vec![raw_turn("user", "I completed the Time Management workshop yesterday afternoon.")]);
    let distractor = ("sess_distractor", "2023/05/01 (Mon) 08:00", vec![raw_turn("user", "Bought tomatoes and basil for pasta.")]);
    let q = "Which event did I attend first, the Time Management workshop or the Python Data webinar?";
    let qdate = "2023/05/24 (Wed) 20:00";
    let src = make_source(&[distractor.clone(), earlier.clone(), later.clone()], q, qdate);
    let norm = make_norm("indep-order-001", q, &[(later.1, later.2.clone()), (distractor.1, distractor.2.clone()), (earlier.1, earlier.2.clone())], Vec::new());

    let expected_order = ["sess_earlier_event", "sess_later_event"];
    let baseline = rank_top_turns(&norm, &src, true, 12).expect("aligned baseline rank");
    let baseline_pts: Vec<_> = baseline.iter().map(|c| (c.valid_from, c.session_id.clone())).collect();
    assert!(check_relative_order_against_expected(&expected_order, &baseline_pts));

    let mut pidx = PersistentLexicalIndex::open_in_memory().unwrap();
    pidx.ingest_longmem_world(&norm, &src, MAX_DURABLE_STATE_BYTES).unwrap();
    let q_day_end = (parse_longmem_datetime(qdate).unwrap() / 1440 + 1) * 1440;
    let pres = pidx.query(q, Some(q_day_end), true, DEFAULT_CANDIDATE_SESSIONS, 12, SnippetMode::PrefixClip).unwrap();
    let persistent_pts: Vec<_> = pres.candidates.iter().map(|c| (c.valid_from, c.session_id.clone())).collect();
    assert!(check_relative_order_against_expected(&expected_order, &persistent_pts));
}
