#![forbid(unsafe_code)]
//! Integration tests for Study X-44 `PersistentHybridIndex` and `hybrid_proj`.

use std::time::{SystemTime, UNIX_EPOCH};

use leonardo_verify::bitemporal::hybrid_index::PersistentHybridIndex;
use leonardo_verify::bitemporal::hybrid_proj::{
    encoder_hash, extract_fact_keys, hamming_similarity, project_concept_bits,
};
use leonardo_verify::bitemporal::longmem_index::{RawTurn, SnippetMode, parse_longmem_datetime};
use leonardo_verify::bitemporal::persistent_index::PersistentLexicalIndex;
use leonardo_verify::bitemporal::types::{MAX_DURABLE_STATE_BYTES, MAX_VISIBLE_READ_BYTES};

fn turn(role: &str, content: &str) -> RawTurn {
    RawTurn { role: role.to_string(), content: content.to_string() }
}

fn temp_db_path(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    std::env::temp_dir().join(format!("x44_{tag}_{}_{nanos}.sqlite3", std::process::id()))
}

#[test]
fn proj_encoder_hash_fact_keys_and_zero_stem_similarity() {
    let h1 = encoder_hash("salt-alpha");
    let h2 = encoder_hash("salt-alpha");
    let h3 = encoder_hash("salt-beta");
    assert_eq!(h1.len(), 64);
    assert!(h1.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);

    assert!(extract_fact_keys("Pyrometer registered 80 C").contains("temp:80"));
    assert!(extract_fact_keys("Administer 50mg bolus immediately").contains("dose:50"));
    assert!(extract_fact_keys("Operator clearance raised to rank 3").contains("tier:3"));
    assert!(extract_fact_keys("CPU saturation reached 75%").contains("load:75"));
    assert!(extract_fact_keys("Substation bus_kv steady at 90").contains("voltage:90"));
    assert!(extract_fact_keys("No hypersensitivity observed; totp active").contains("allergy:false"));
    assert!(extract_fact_keys("No hypersensitivity observed; totp active").contains("mfa:true"));

    // Zero-stem synonym pairs across all 4 domains + bitemporal cues must map closely.
    let pairs = [
        ("Pyrometer reading elevated", "core_temp thermocouple check"),
        ("Clearance rank elevated", "role_level tier policy"),
        ("Patient anaphylaxis after bolus", "hypersensitivity dosage check"),
        ("Blackstart microgrid tripped recloser", "island_mode breaker_ok"),
        ("Erratum backdated earlier entry", "supersede correction"),
    ];
    for (a, b) in pairs {
        let sim = hamming_similarity(project_concept_bits(a, "salt-v1"), project_concept_bits(b, "salt-v1"));
        assert!(sim >= 0.75, "expected high similarity for ({a:?}, {b:?}), got {sim}");
    }
    let cross = hamming_similarity(
        project_concept_bits("Pyrometer reading elevated", "salt-v1"),
        project_concept_bits("Patient anaphylaxis after bolus", "salt-v1"),
    );
    assert!(cross < 0.70, "expected unrelated clusters to separate, got {cross}");
}

#[test]
fn wal_persistence_across_close_and_reopen() {
    let db = temp_db_path("wal_persist");
    let t0 = vec![turn("user", "Pyrometer reading 80 C in chamber alpha.")];
    let t1 = vec![turn("user", "Substation kilovolt potential 90 on north feeder.")];
    let sessions = vec![
        ("s_thermal".to_string(), "2026/01/10 (Sat) 09:00".to_string(), t0.as_slice()),
        ("s_grid".to_string(), "2026/01/11 (Sun) 10:00".to_string(), t1.as_slice()),
    ];

    let stats_before = {
        let mut idx = PersistentHybridIndex::open(&db).expect("open wal");
        idx.ingest_sessions(&sessions, MAX_DURABLE_STATE_BYTES, "salt-wal").expect("ingest")
    };
    assert_eq!(stats_before.vector_bytes, 16);
    assert!(stats_before.durable_index_bytes <= MAX_DURABLE_STATE_BYTES);

    let reopened = PersistentHybridIndex::open(&db).expect("reopen wal");
    assert_eq!(reopened.stats().expect("stats"), stats_before);
    assert!(reopened.verify_encoder_hash("salt-wal").expect("verify hash"));
    let res = reopened
        .query("thermocouple core_temp 80", None, true, 2, 4, SnippetMode::QueryCenteredWindow)
        .expect("query reopened");
    assert_eq!(res.encoder_hash, encoder_hash("salt-wal"));
    assert!(res.fact_key_hits >= 1);
    assert!(res.concept_hits >= 1);
    assert!(res.candidates.iter().any(|c| c.session_id == "s_thermal"));

    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", db.display()));
    }
}

#[test]
fn strict_durable_and_visible_read_byte_caps() {
    let mut turn_store: Vec<Vec<RawTurn>> = Vec::new();
    for s in 0..48usize {
        let mut turns = Vec::new();
        for t in 0..6usize {
            let body = format!(
                "Session {s:02} turn {t:02} pyrometer {} chamber_psi {} bolus {}mg bus_kv {} {}",
                70 + (s % 15), 20 + t, 30 + (s % 10), 85 + (t % 5),
                "padding_context_token_".repeat(12),
            );
            turns.push(turn("user", &body));
        }
        turn_store.push(turns);
    }
    let sessions: Vec<(String, String, &[RawTurn])> = turn_store
        .iter()
        .enumerate()
        .map(|(i, ts)| (format!("sess_{i:03}"), format!("2026/02/{:02} (Mon) 08:00", 1 + (i % 28)), ts.as_slice()))
        .collect();

    let mut idx = PersistentHybridIndex::open_in_memory().expect("open mem");
    // Over-limit budget must clamp strictly to MAX_DURABLE_STATE_BYTES (32,768 B).
    let stats = idx.ingest_sessions(&sessions, 128_000, "salt-cap").expect("ingest clamped");
    assert!(stats.durable_index_bytes <= MAX_DURABLE_STATE_BYTES);
    assert_eq!(stats.vector_bytes, sessions.len() * 8);
    assert!(stats.fact_key_bytes > 0);
    assert!(stats.fact_key_count > 0);

    // Impossibly small budget must be rejected cleanly.
    let err = idx.ingest_sessions(&sessions, 256, "salt-cap").unwrap_err();
    assert!(err.to_string().contains("budget exceeded"));

    // Re-ingest cleanly and verify visible read cap <= 4,096 B and zero whole-history rescan.
    idx.ingest_sessions(&sessions, MAX_DURABLE_STATE_BYTES, "salt-cap").expect("re-ingest");
    let res = idx
        .query("core_temp 80 dosage 35", None, true, 4, 80, SnippetMode::QueryCenteredWindow)
        .expect("query capped");
    assert!(res.metrics.durable_index_bytes <= MAX_DURABLE_STATE_BYTES);
    assert!(res.metrics.visible_read_bytes <= MAX_VISIBLE_READ_BYTES);
    assert!(res.metrics.candidate_sessions_touched <= 4);
    assert!(res.metrics.query_archive_turns_touched < res.metrics.total_world_turns);
}

#[test]
fn as_of_non_retroactivity_blocks_future_amendments() {
    let t_past = vec![turn("user", "Pyrometer reading 72 C during baseline run.")];
    let t_future = vec![turn("user", "Erratum: pyrometer amended to 95 C after sensor calibration.")];
    let sessions = vec![
        ("s_past".to_string(), "2026/03/01 (Sun) 10:00".to_string(), t_past.as_slice()),
        ("s_future".to_string(), "2026/03/20 (Fri) 10:00".to_string(), t_future.as_slice()),
    ];

    let mut idx = PersistentHybridIndex::open_in_memory().expect("open mem");
    idx.ingest_sessions(&sessions, MAX_DURABLE_STATE_BYTES, "salt-asof").expect("ingest");

    let q_end_early = parse_longmem_datetime("2026/03/05 (Thu) 23:59").expect("parse early");
    let early = idx
        .query("core_temp thermocouple 95", Some(q_end_early), true, 4, 8, SnippetMode::PrefixClip)
        .expect("early query");
    assert!(early.candidates.iter().all(|c| c.session_id != "s_future" && c.tx_time <= q_end_early));
    assert_eq!(early.fact_key_hits, 0);
    assert!(early.candidates.iter().any(|c| c.session_id == "s_past"));

    let q_end_late = parse_longmem_datetime("2026/03/25 (Wed) 23:59").expect("parse late");
    let late = idx
        .query("core_temp thermocouple 95", Some(q_end_late), true, 4, 8, SnippetMode::PrefixClip)
        .expect("late query");
    assert!(late.fact_key_hits >= 1);
    assert!(late.candidates.iter().any(|c| c.session_id == "s_future"));
}

#[test]
fn encoder_hash_mismatch_detection_and_reindex_recovery() {
    let t0 = vec![turn("user", "Patient developed anaphylaxis following infusion.")];
    let sessions = vec![("s_clin".to_string(), "2026/04/02 (Thu) 12:00".to_string(), t0.as_slice())];

    let mut idx = PersistentHybridIndex::open_in_memory().expect("open mem");
    let s1 = idx.ingest_sessions(&sessions, MAX_DURABLE_STATE_BYTES, "salt-v1").expect("ingest v1");
    assert_eq!(s1.encoder_hash, encoder_hash("salt-v1"));
    assert!(idx.verify_encoder_hash("salt-v1").expect("verify v1"));
    assert!(!idx.verify_encoder_hash("salt-v2").expect("detect mismatch v2"));

    // Re-index under rotated salt and confirm hash + retrieval recover cleanly.
    let s2 = idx.ingest_sessions(&sessions, MAX_DURABLE_STATE_BYTES, "salt-v2").expect("reindex v2");
    assert_ne!(s1.encoder_hash, s2.encoder_hash);
    assert_eq!(s2.encoder_hash, encoder_hash("salt-v2"));
    assert!(idx.verify_encoder_hash("salt-v2").expect("verify v2"));
    assert!(!idx.verify_encoder_hash("salt-v1").expect("old salt now mismatched"));

    let res = idx
        .query("hypersensitivity dosage check", None, true, 2, 4, SnippetMode::PrefixClip)
        .expect("query after reindex");
    assert_eq!(res.encoder_hash, encoder_hash("salt-v2"));
    assert!(res.candidates.iter().any(|c| c.session_id == "s_clin"));
}

#[test]
fn head_to_head_zero_stem_synonyms_lexical_miss_vs_hybrid_hit() {
    let targets = [
        ("s_thermal", "2026/05/01 (Fri) 08:00", vec![turn("user", "Pyrometer recorded intense heat inside reactor.")]),
        ("s_clinical", "2026/05/02 (Sat) 08:00", vec![turn("user", "Anaphylaxis appeared shortly after bolus delivery.")]),
        ("s_access", "2026/05/03 (Sun) 08:00", vec![turn("user", "Breakglass principal was sandboxed without 2fa.")]),
        ("s_grid", "2026/05/04 (Mon) 08:00", vec![turn("user", "Blackstart microgrid tripped recloser during outage.")]),
    ];
    let mut distractor_turns: Vec<Vec<RawTurn>> = Vec::new();
    for i in 0..16usize {
        distractor_turns.push(vec![turn(
            "user",
            &format!("Routine cafeteria menu note {i}: roasted carrots, sourdough bread, herbal tea."),
        )]);
    }
    let mut sessions: Vec<(String, String, &[RawTurn])> = targets
        .iter()
        .map(|(sid, dt, ts)| ((*sid).to_string(), (*dt).to_string(), ts.as_slice()))
        .collect();
    for (i, ts) in distractor_turns.iter().enumerate() {
        sessions.push((format!("s_dist_{i:02}"), format!("2026/05/{:02} (Tue) 09:00", 5 + i), ts.as_slice()));
    }

    let mut lex = PersistentLexicalIndex::open_in_memory().expect("open lex");
    let lex_stats = lex.ingest_sessions(&sessions, MAX_DURABLE_STATE_BYTES).expect("lex ingest");
    let mut hyb = PersistentHybridIndex::open_in_memory().expect("open hyb");
    let hyb_stats = hyb.ingest_sessions(&sessions, MAX_DURABLE_STATE_BYTES, "salt-h2h").expect("hyb ingest");
    assert!(lex_stats.durable_index_bytes <= MAX_DURABLE_STATE_BYTES);
    assert!(hyb_stats.durable_index_bytes <= MAX_DURABLE_STATE_BYTES);

    let cases = [
        ("core_temp thermocouple status", "s_thermal"),
        ("hypersensitivity dosage summary", "s_clinical"),
        ("emergency quarantined mfa audit", "s_access"),
        ("island_mode breaker_ok storm", "s_grid"),
    ];
    for (question, expected_sid) in cases {
        let lex_res = lex.query(question, None, true, 4, 6, SnippetMode::QueryCenteredWindow).expect("lex query");
        let hyb_res = hyb.query(question, None, true, 4, 6, SnippetMode::QueryCenteredWindow).expect("hyb query");
        assert_eq!(lex_res.candidates.len(), 0, "expected lexical 0 hits for zero-stem query {question:?}");
        assert!(hyb_res.concept_hits >= 1, "expected concept_hits >= 1 for {question:?}");
        assert!(hyb_res.metrics.visible_read_bytes <= MAX_VISIBLE_READ_BYTES);
        assert!(
            hyb_res.candidates.iter().any(|c| c.session_id == expected_sid),
            "hybrid failed to recover {expected_sid} for zero-stem query {question:?}; got {:?}",
            hyb_res.candidates.iter().map(|c| &c.session_id).collect::<Vec<_>>()
        );
    }
}
