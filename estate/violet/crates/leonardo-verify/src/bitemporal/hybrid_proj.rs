#![forbid(unsafe_code)]
//! Deterministic concept-cluster SimHash/LSH projection and canonical fact-key extraction for Study X-44.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use sha2::{Digest, Sha256};

const PROJ_VERSION: &str = "x44-hybrid-proj-v1";
type Cluster = (&'static str, bool, &'static [&'static str]);

const CLUSTERS: &[Cluster] = &[
    ("tier", false, &["clearance", "tier", "rank", "role_level"]),
    ("risk", false, &["threat", "hazard", "danger", "risk_score", "risk"]),
    ("load", false, &["cpu", "utilization", "saturation", "load_pct", "load"]),
    ("quota", false, &["allowance", "allocation", "consumption", "quota_used", "quota"]),
    ("mfa", true, &["2fa", "otp", "totp", "authenticator", "mfa"]),
    ("verified", true, &["vetted", "attested", "audited", "verified"]),
    ("emergency", true, &["breakglass", "incident", "crisis", "emergency"]),
    ("isolated", true, &["isolated", "jailed", "quarantined", "sandboxed"]),
    ("temp", false, &["pyrometer", "thermocouple", "heat", "core_temp", "temp", "temperature"]),
    ("pressure", false, &["pressure", "barometric", "chamber_psi", "psi"]),
    ("coolant", false, &["flow", "chiller", "cryo", "coolant_pct", "coolant"]),
    ("wattage", false, &["wattage", "output", "thermal_load"]),
    ("interlock", true, &["interlock", "scram", "cutoff", "trip_armed"]),
    ("vent", true, &["vent", "relief", "purge", "bypass_open"]),
    ("sensor", true, &["sensor", "probe", "telemetry", "probe_ok"]),
    ("lockout", true, &["lockout", "override", "manual_lock"]),
    ("dose", false, &["dosage", "bolus", "infusion", "dose_mg", "dose"]),
    ("weight", false, &["weight", "mass", "body_kg", "patient_kg"]),
    ("renal", false, &["creatinine", "egfr", "kidney", "renal_score", "renal"]),
    ("age", false, &["age", "years", "pediatric", "age_yrs"]),
    ("allergy", true, &["hypersensitivity", "anaphylaxis", "reaction", "allergy_flag", "allergy"]),
    ("pregnant", true, &["pregnancy", "gestation", "maternal", "pregnant"]),
    ("attending", true, &["attending", "cosign", "pharmacist", "attending_ok"]),
    ("stat", true, &["stat", "urgent", "code_blue", "stat_order"]),
    ("voltage", false, &["bus_kv", "kilovolt", "potential", "voltage_kv", "voltage"]),
    ("feeder", false, &["feeder", "demand", "draw", "feeder_pct"]),
    ("reserve", false, &["battery", "storage", "soc", "reserve_pct", "reserve"]),
    ("freq", false, &["frequency", "hertz", "drift", "freq_dev"]),
    ("breaker", true, &["breaker", "relay", "recloser", "breaker_ok"]),
    ("island", true, &["island", "blackstart", "microgrid", "island_mode"]),
    ("dispatch", true, &["dispatch", "operator", "scada", "dispatch_ok"]),
    ("storm", true, &["storm", "outage", "shed", "shed_active"]),
    ("bitemporal", false, &["amend", "revise", "supersede", "retract", "rescind", "backdate", "effective", "correction", "erratum"]),
    ("backpressure", false, &["backpressure", "high_water", "pending_bytes", "queue_cap", "frame_buf"]),
    ("eof_drain", true, &["eof", "drain", "half_close", "fin_recv", "graceful_close", "flushed"]),
    ("epoch_fence", false, &["epoch", "fencing", "lease_gen", "term_id", "stale_token"]),
    ("backoff_retry", false, &["backoff", "retry", "jitter_cap", "max_delay", "attempt_limit"]),
    ("handshake_tls", true, &["tls", "handshake", "alpn", "cipher_ready", "session_established"]),
    ("rate_bucket", false, &["token_bucket", "burst_cap", "refill_rate", "tokens_avail", "throttle"]),
    ("circuit_breaker", true, &["circuit_breaker", "half_open", "circuit_open", "trip_failures", "probe_allow"]),
    ("seq_window", false, &["seq_num", "reorder", "credit_window", "ack_dedup", "keepalive", "idle_timeout"]),
];

/// Deterministic 64-hex SHA-256 pinning the exact projection table and `salt`.
pub fn encoder_hash(salt: &str) -> String {
    let mut h = Sha256::new();
    h.update(PROJ_VERSION.as_bytes());
    h.update([0u8]);
    for &(id, is_flag, aliases) in CLUSTERS {
        h.update(id.as_bytes());
        h.update([u8::from(is_flag)]);
        for &a in aliases { h.update(a.as_bytes()); h.update([0x1fu8]); }
        h.update([0x1eu8]);
    }
    h.update(salt.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in h.finalize() { let _ = write!(&mut hex, "{b:02x}"); }
    hex
}

/// Return aliases for a canonical concept ID (used to center query snippets on synonyms).
pub fn concept_aliases(id: &str) -> &'static [&'static str] {
    CLUSTERS.iter().find(|c| c.0 == id).map_or(&[], |c| c.2)
}

/// Extract canonical domain/bitemporal concept IDs present in `text`.
pub fn extract_concept_ids(text: &str) -> BTreeSet<&'static str> {
    detect_concepts(&tokenize_items(text)).into_iter().map(|(_, _, c)| c.0).collect()
}

/// Deterministically extract normalized `(canonical_concept:value)` fact keys at ingest/query time.
pub fn extract_fact_keys(text: &str) -> BTreeSet<String> {
    let items = tokenize_items(text);
    let hits = detect_concepts(&items);
    let mut cpos = vec![false; items.len()];
    for &(s, e, &(id, _, _)) in &hits { if id != "bitemporal" { cpos[s..e].fill(true); } }
    let mut keys = BTreeSet::new();
    for (s, e, &(id, is_flag, _)) in hits {
        if id == "bitemporal" { continue; }
        let val = if is_flag { Some(find_flag_value(&items, &cpos, s, e).unwrap_or_else(|| "true".into())) }
        else { scan_window(&items, &cpos, s, e, 4, parse_numeric_token).or_else(|| scan_window(&items, &cpos, s, e, 2, |w| parse_bool(w).map(str::to_string))) };
        if let Some(v) = val { keys.insert(format!("{id}:{v}")); }
    }
    keys
}

/// Compact 64-d 1-bit (`8 B`/entry) deterministic SimHash/LSH bitvector keyed by `salt`.
pub fn project_concept_bits(text: &str, salt: &str) -> u64 {
    let (concepts, ngrams) = (extract_concept_ids(text), extract_char_4grams(text));
    if concepts.is_empty() && ngrams.is_empty() { return feature_hash(salt, "empty", ""); }
    let (mut acc, unit, cvec) = ([0i64; 64], (ngrams.len() as i64).max(64), concepts.into_iter().collect::<Vec<_>>());
    for &cid in &cvec { add_simhash(&mut acc, feature_hash(salt, "c", cid), unit * 4); }
    for (i, &c1) in cvec.iter().take(6).enumerate() {
        for &c2 in cvec.iter().take(6).skip(i + 1) { add_simhash(&mut acc, feature_hash(salt, "p", &format!("{c1}+{c2}")), unit); }
    }
    for ng in &ngrams { add_simhash(&mut acc, feature_hash(salt, "g", ng), 1); }
    acc.iter().enumerate().fold(0u64, |bits, (i, &v)| if v >= 0 { bits | (1u64 << i) } else { bits })
}

/// Normalized Hamming similarity in `[0.0, 1.0]` over 64-bit concept signatures.
pub fn hamming_similarity(a: u64, b: u64) -> f64 { (64 - (a ^ b).count_ones()) as f64 / 64.0 }

enum LexItem { Word(String), Sep }

fn tokenize_items(text: &str) -> Vec<LexItem> {
    let (mut out, chars, mut i) = (Vec::new(), text.chars().collect::<Vec<_>>(), 0usize);
    while i < chars.len() {
        let ch = chars[i];
        let is_neg = ch == '-' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
        if ch.is_alphanumeric() || ch == '_' || is_neg {
            let start = i;
            i += 1;
            while i < chars.len() {
                let c = chars[i];
                if c.is_alphanumeric() || c == '_' || (c == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()) { i += 1; }
                else { break; }
            }
            let w = chars[start..i].iter().collect::<String>().to_lowercase();
            if matches!(w.as_str(), "and" | "but" | "while" | "for" | "whereas") {
                if matches!(out.last(), Some(LexItem::Word(_))) { out.push(LexItem::Sep); }
            } else if !w.is_empty() { out.push(LexItem::Word(w)); }
        } else {
            if matches!(ch, ',' | ';' | '\n' | '\r' | '?' | '!' | '.') && matches!(out.last(), Some(LexItem::Word(_))) {
                out.push(LexItem::Sep);
            }
            i += 1;
        }
    }
    out
}

fn detect_concepts(items: &[LexItem]) -> Vec<(usize, usize, &'static Cluster)> {
    let (mut hits, mut i) = (Vec::new(), 0usize);
    while i < items.len() {
        if let LexItem::Word(w1) = &items[i] {
            if i + 1 < items.len() && let LexItem::Word(w2) = &items[i + 1]
                && let Some(c) = match_cluster(&format!("{w1}_{w2}"))
            {
                hits.push((i, i + 2, c));
                i += 2;
                continue;
            }
            if let Some(c) = match_cluster(w1) { hits.push((i, i + 1, c)); }
        }
        i += 1;
    }
    hits
}

fn match_cluster(tok: &str) -> Option<&'static Cluster> { CLUSTERS.iter().find(|c| c.2.iter().any(|&a| alias_matches(tok, a))) }

fn alias_matches(tok: &str, alias: &str) -> bool {
    if tok == alias { return true; }
    if alias.len() < 4 { return false; }
    if let Some(rem) = tok.strip_prefix(alias) && matches!(rem, "s" | "es" | "ed" | "d" | "ing" | "er" | "ers" | "ment") { return true; }
    if alias.len() >= 5 && let Some(stem) = alias.strip_suffix('e')
        && let Some(rem) = tok.strip_prefix(stem) && matches!(rem, "ed" | "ing" | "es" | "er")
    { return true; }
    false
}

fn find_flag_value(items: &[LexItem], cpos: &[bool], start: usize, end: usize) -> Option<String> {
    for back in 1..=2 {
        if start >= back && let LexItem::Word(w) = &items[start - back]
            && matches!(w.as_str(), "no" | "not" | "never" | "without" | "absent" | "false" | "off" | "disabled" | "none" | "unverified")
        {
            return Some("false".into());
        }
    }
    scan_window(items, cpos, start, end, 3, |w| parse_bool(w).map(str::to_string).or_else(|| parse_numeric_token(w)))
}

fn scan_window<F: Fn(&str) -> Option<String>>(items: &[LexItem], cpos: &[bool], start: usize, end: usize, radius: usize, parse: F) -> Option<String> {
    let (mut fwd, mut bwd) = (true, true);
    for d in 1..=radius {
        if fwd && let Some(idx) = end.checked_add(d - 1) && idx < items.len() {
            match &items[idx] {
                LexItem::Sep => fwd = false,
                LexItem::Word(_) if cpos[idx] => fwd = false,
                LexItem::Word(w) => if let Some(v) = parse(w) { return Some(v); }
            }
        }
        if bwd && start >= d {
            match &items[start - d] {
                LexItem::Sep => bwd = false,
                LexItem::Word(_) if cpos[start - d] => bwd = false,
                LexItem::Word(w) => if let Some(v) = parse(w) { return Some(v); }
            }
        }
    }
    None
}

fn parse_bool(w: &str) -> Option<&'static str> {
    if matches!(w, "true" | "yes" | "on" | "ok" | "armed" | "open" | "active" | "enabled" | "confirmed" | "present" | "positive" | "triggered" | "engaged") { Some("true") }
    else if matches!(w, "false" | "no" | "off" | "disabled" | "none" | "absent" | "negative" | "clear" | "cleared" | "denied" | "failed" | "inactive" | "disarmed" | "closed") { Some("false") }
    else { None }
}

fn parse_numeric_token(w: &str) -> Option<String> {
    if match_cluster(w).is_some() { return None; }
    let bytes = w.as_bytes();
    let mut i = usize::from(bytes.first() == Some(&b'-'));
    let dstart = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() { i += 1; }
    if i == dstart { return None; }
    if i < bytes.len() && bytes[i] == b'.' {
        let dot = i;
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() { i += 1; }
        if i == dot + 1 { i = dot; }
    }
    if !matches!(&w[i..], "" | "c" | "f" | "k" | "mg" | "mcg" | "g" | "kg" | "kv" | "v" | "hz" | "kw" | "mw" | "psi" | "pct" | "yrs" | "yr" | "y" | "ms" | "s" | "m") { return None; }
    let val: f64 = w[..i].parse().ok()?;
    if !val.is_finite() { return None; }
    if (val - val.trunc()).abs() < 1e-9 { Some((val.trunc() as i64).to_string()) }
    else { Some(format!("{val:.4}").trim_end_matches('0').trim_end_matches('.').to_string()) }
}

fn extract_char_4grams(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for tok in text.split(|c: char| !c.is_alphanumeric()) {
        let chars: Vec<char> = tok.to_lowercase().chars().collect();
        if chars.len() >= 4 { for win in chars.windows(4) { out.insert(win.iter().collect()); } }
        else if chars.len() >= 2 { out.insert(chars.into_iter().collect()); }
    }
    out
}

fn feature_hash(salt: &str, kind: &str, feat: &str) -> u64 {
    let mut h = Sha256::new();
    for part in [salt.as_bytes(), &[0], kind.as_bytes(), &[0], feat.as_bytes()] { h.update(part); }
    let d = h.finalize();
    u64::from_le_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]])
}

fn add_simhash(acc: &mut [i64; 64], hash: u64, weight: i64) {
    for (bit, slot) in acc.iter_mut().enumerate() { *slot += if (hash >> bit) & 1 == 1 { weight } else { -weight }; }
}
