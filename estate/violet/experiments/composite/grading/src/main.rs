use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Write,
};
use violet_campaign_verification::domain;

type R<T> = Result<T, String>;
fn text<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing {k}"))
}
fn read(p: &str) -> R<(Vec<Value>, String)> {
    let raw = fs::read(p).map_err(|e| e.to_string())?;
    let hash = format!("{:x}", Sha256::digest(&raw));
    let s = std::str::from_utf8(&raw).map_err(|e| e.to_string())?;
    let rows = s
        .lines()
        .enumerate()
        .map(|(i, l)| serde_json::from_str(l).map_err(|e| format!("line {}: {e}", i + 1)))
        .collect::<R<Vec<_>>>()?;
    Ok((rows, hash))
}
#[derive(Clone, Copy)]
struct Score {
    first: bool,
    covered: bool,
    elapsed: f64,
    elapsed_available: bool,
    attempted: bool,
    valid: bool,
}
fn outcome(
    row: Option<&Value>,
    case: &Value,
    expected: &[i32],
    policy: Option<&Value>,
) -> R<Score> {
    let fail = Score {
        first: false,
        covered: false,
        elapsed: 0.,
        elapsed_available: false,
        attempted: false,
        valid: false,
    };
    let Some(row) = row else { return Ok(fail) };
    let fail = Score {
        attempted: true,
        ..fail
    };
    let Some(t) = row
        .get("elapsed_ms")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x >= 0.)
    else {
        return Ok(fail);
    };
    let available = row
        .get("elapsed_available")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let fail = Score {
        elapsed: t,
        elapsed_available: available,
        ..fail
    };
    let Some(pool) = row.get("pool").and_then(Value::as_array) else {
        return Ok(Score { elapsed: t, ..fail });
    };
    if let Some(policy) = policy {
        let cap = policy
            .get("max_pool")
            .and_then(Value::as_u64)
            .filter(|n| *n > 0)
            .ok_or("invalid pool cap")?;
        if pool.len() as u64 > cap {
            return Ok(fail);
        }
        if let Some(deadline) = policy.get("deadline_ms").and_then(Value::as_f64) {
            if !deadline.is_finite() || deadline <= 0.0 {
                return Err("invalid deadline".into());
            }
            if !available || t > deadline {
                return Ok(fail);
            }
        }
    }
    let n = case
        .get("choices")
        .and_then(Value::as_array)
        .ok_or("invalid case choices")?
        .len();
    let mut seen = BTreeSet::new();
    let mut valid = Vec::new();
    for bit in pool {
        let Some(bit) = bit.as_str() else {
            return Ok(Score { elapsed: t, ..fail });
        };
        if bit.len() != n || !bit.bytes().all(|c| c == b'0' || c == b'1') || !seen.insert(bit) {
            return Ok(Score { elapsed: t, ..fail });
        }
        valid.push(domain(case, bit)? == expected);
    }
    if valid.is_empty() {
        return Ok(Score { elapsed: t, ..fail });
    }
    Ok(Score {
        first: valid[0],
        covered: valid.iter().any(|v| *v),
        elapsed: t,
        elapsed_available: available,
        attempted: true,
        valid: true,
    })
}
fn sample(seed: &mut u64, n: u64) -> usize {
    let zone = u64::MAX - u64::MAX % n;
    loop {
        *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = *seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        if z < zone {
            return (z % n) as usize;
        }
    }
}
fn run() -> R<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 7 {
        return Err("usage: composite-grading ORACLE_JSONL PREDICTIONS_JSONL OUTPUT_JSONL SUMMARY_JSON CHALLENGER CONTROL [CONTROL ...]".into());
    }
    let (oracle, oh) = read(&args[1])?;
    let (pred, ph) = read(&args[2])?;
    let challenger = &args[5];
    let policy_pos = args.iter().position(|a| a == "--policy");
    let end = policy_pos.unwrap_or(args.len());
    if end < 7 || policy_pos.is_some_and(|p| p + 2 != args.len()) {
        return Err("invalid policy arguments".into());
    }
    let controls = &args[6..end];
    let (policy, policy_hash) = if let Some(p) = policy_pos {
        let b = fs::read(&args[p + 1]).map_err(|e| e.to_string())?;
        let h = format!("{:x}", Sha256::digest(&b));
        (
            Some(serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())?),
            Some(h),
        )
    } else {
        (None, None)
    };
    let mut names = BTreeSet::new();
    names.insert(challenger.clone());
    for c in controls {
        if !names.insert(c.clone()) {
            return Err("duplicate arm".into());
        }
    }
    if let Some(p) = &policy {
        let map = p.as_object().ok_or("policy must be object")?;
        if map.len() != names.len() || names.iter().any(|n| !map.contains_key(n)) {
            return Err("policy arm mismatch".into());
        }
    }
    let mut forecasts = BTreeMap::new();
    for p in &pred {
        let id = text(p, "id")?.to_owned();
        let arm = text(p, "arm")?.to_owned();
        if !names.contains(&arm) {
            return Err("unexpected arm".into());
        }
        if forecasts.insert((id, arm), p).is_some() {
            return Err("duplicate prediction".into());
        }
    }
    let mut ids = BTreeSet::new();
    let mut records = Vec::new();
    let mut grouped: BTreeMap<String, Vec<BTreeMap<String, Score>>> = BTreeMap::new();
    let mut group_strata = BTreeMap::<String, usize>::new();
    for row in &oracle {
        let id = text(row, "id")?;
        let group = text(row, "group")?;
        if !ids.insert(id.to_owned()) {
            return Err("duplicate oracle id".into());
        }
        let case = row.get("case").ok_or("missing case")?;
        let slots = case
            .get("choices")
            .and_then(Value::as_array)
            .ok_or("missing choices")?
            .len();
        if !(3..=6).contains(&slots) {
            return Err("invalid slot stratum".into());
        }
        if group_strata
            .insert(group.to_owned(), slots)
            .is_some_and(|old| old != slots)
        {
            return Err("group spans slot strata".into());
        }
        let expected = row
            .get("expected")
            .and_then(Value::as_array)
            .ok_or("missing expected")?
            .iter()
            .map(|v| {
                v.as_i64()
                    .and_then(|x| i32::try_from(x).ok())
                    .ok_or("bad expected".to_owned())
            })
            .collect::<R<Vec<_>>>()?;
        if expected.len() != 81 {
            return Err("expected must contain 81 points".into());
        }
        let mut scores = BTreeMap::new();
        let mut arms = serde_json::Map::new();
        for name in &names {
            let s = outcome(
                forecasts.remove(&(id.to_owned(), name.clone())),
                case,
                &expected,
                policy.as_ref().and_then(|p| p.get(name)),
            )?;
            arms.insert(
                name.clone(),
                json!({"first":s.first,"covered":s.covered,"elapsed_ms":s.elapsed,"elapsed_available":s.elapsed_available,"attempted":s.attempted,"valid":s.valid}),
            );
            scores.insert(name.clone(), s);
        }
        records.push(json!({"id":id,"group":group,"slots":slots,"arms":arms}));
        grouped.entry(group.to_owned()).or_default().push(scores);
    }
    if oracle.is_empty() || !forecasts.is_empty() {
        return Err("empty oracle or unknown prediction id".into());
    }
    let n = records.len();
    let mut arm_metrics = serde_json::Map::new();
    for name in &names {
        let vals: Vec<Score> = grouped.values().flatten().map(|r| r[name]).collect();
        let first = vals.iter().filter(|s| s.first).count();
        let covered = vals.iter().filter(|s| s.covered).count();
        arm_metrics.insert(name.clone(),json!({"n":n,"first":first,"coverage":covered,"conditional_selection":if covered>0{Some(first as f64/covered as f64)}else{None},"failed_outputs":vals.iter().filter(|s|!s.valid).count()}));
    }
    let mut contrasts = serde_json::Map::new();
    for control in controls {
        let vals: Vec<_> = grouped.values().flatten().collect();
        let rescue = vals
            .iter()
            .filter(|r| r[challenger].first && !r[control].first)
            .count();
        let loss = vals
            .iter()
            .filter(|r| !r[challenger].first && r[control].first)
            .count();
        let gain = (rescue as f64 - loss as f64) / n as f64;
        let mut strata: BTreeMap<usize, Vec<_>> = BTreeMap::new();
        for (group, cases) in &grouped {
            strata.entry(group_strata[group]).or_default().push(cases);
        }
        let mut rng = 0x53994b5b_u64;
        let mut boot = Vec::with_capacity(20000);
        for _ in 0..20000 {
            let mut diff = 0i64;
            let mut count = 0usize;
            for groups in strata.values() {
                for _ in 0..groups.len() {
                    for r in groups[sample(&mut rng, groups.len() as u64)] {
                        diff += i64::from(r[challenger].first) - i64::from(r[control].first);
                        count += 1
                    }
                }
            }
            boot.push(diff as f64 / count as f64)
        }
        boot.sort_by(f64::total_cmp);
        let lower = boot[499];
        contrasts.insert(control.clone(),json!({"rescues":rescue,"losses":loss,"gain":gain,"paired_group_bootstrap_95_lower":lower,"paired_group_bootstrap_95_upper":boot[19499],"gain_at_least_5pp":gain>=0.05,"lower_positive":lower>0.0}));
    }
    let summary = json!({"schema":1,"oracle_sha256":oh,"predictions_sha256":ph,"policy_sha256":policy_hash,"cases":n,"groups":grouped.len(),"slot_strata":(3..=6).map(|slots|(slots.to_string(),group_strata.values().filter(|v|**v==slots).count())).collect::<BTreeMap<_,_>>(),"bootstrap":{"replicates":20000,"seed":"53994b5b","method":"paired group resampling within slot strata, percentile 2.5/97.5, case weighted"},"arms":arm_metrics,"contrasts":contrasts});
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[3])
        .map_err(|e| e.to_string())?;
    for r in records {
        writeln!(out, "{r}").map_err(|e| e.to_string())?
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[4])
        .map_err(|e| e.to_string())?;
    writeln!(file, "{}", serde_json::to_string_pretty(&summary).unwrap())
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("grading: {e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_full_domain_and_rejects_invalid_pools() {
        let c = json!({"choices":[["+","-"]],"ast":{"node":"binary","op":{"slot":0},"left":{"node":"x"},"right":{"node":"y"}}});
        let expected = domain(&c, "0").unwrap();
        let s = outcome(
            Some(&json!({"pool":["1","0"],"elapsed_ms":2})),
            &c,
            &expected,
            None,
        )
        .unwrap();
        assert!(!s.first && s.covered && s.valid);
        for p in [
            json!({"pool":["0","0"],"elapsed_ms":2}),
            json!({"pool":["2"],"elapsed_ms":2}),
            json!({"pool":[],"elapsed_ms":2}),
            json!({"pool":["0"],"elapsed_ms":-1}),
        ] {
            let s = outcome(Some(&p), &c, &expected, None).unwrap();
            assert!(!s.valid && !s.first && !s.covered)
        }
        assert!(!outcome(None, &c, &expected, None).unwrap().valid);
    }
    #[test]
    fn enforces_pool_caps_and_deadlines() {
        let c = json!({"choices":[["+","-"]],"ast":{"node":"binary","op":{"slot":0},"left":{"node":"x"},"right":{"node":"y"}}});
        let expected = domain(&c, "0").unwrap();
        let policy = json!({"max_pool":1,"deadline_ms":5000});
        assert!(
            outcome(
                Some(&json!({"pool":["0"],"elapsed_ms":5000})),
                &c,
                &expected,
                Some(&policy)
            )
            .unwrap()
            .first
        );
        assert!(
            !outcome(
                Some(&json!({"pool":["0"],"elapsed_ms":5000.01})),
                &c,
                &expected,
                Some(&policy)
            )
            .unwrap()
            .valid
        );
        assert!(
            !outcome(
                Some(&json!({"pool":["0","1"],"elapsed_ms":1})),
                &c,
                &expected,
                Some(&policy)
            )
            .unwrap()
            .valid
        );
        assert!(
            !outcome(
                Some(&json!({"pool":["0"],"elapsed_ms":1,"elapsed_available":false})),
                &c,
                &expected,
                Some(&policy)
            )
            .unwrap()
            .valid
        );
        assert!(
            !outcome(None, &c, &expected, Some(&policy))
                .unwrap()
                .attempted
        );
    }
    #[test]
    fn detects_branch_boundary() {
        let c = json!({"choices":[[">",">="]],"ast":{"node":"branch","test":{"op":{"slot":0},"left":{"node":"x"},"right":{"node":"literal","value":0}},"then":{"node":"literal","value":1},"else":{"node":"literal","value":0}}});
        let a = domain(&c, "0").unwrap();
        let b = domain(&c, "1").unwrap();
        assert_ne!(a, b);
        assert_eq!(a.iter().zip(&b).filter(|(x, y)| x != y).count(), 9);
    }
    #[test]
    fn sampling_is_reproducible_and_bounded() {
        let mut a = 1;
        let mut b = 1;
        for _ in 0..1000 {
            let x = sample(&mut a, 7);
            assert_eq!(x, sample(&mut b, 7));
            assert!(x < 7)
        }
    }
}
