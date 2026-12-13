// Independent replay of frozen pool predictions and producer scoring receipts.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use violet_campaign_verification::domain;
type R<T> = Result<T, String>;
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn bytes(p: &str) -> R<Vec<u8>> {
    fs::read(p).map_err(|e| e.to_string())
}
fn strval<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing {k}"))
}
fn jsonfile(p: &str) -> R<Value> {
    serde_json::from_slice(&bytes(p)?).map_err(|e| e.to_string())
}
fn rows(p: &str) -> R<Vec<Value>> {
    std::str::from_utf8(&bytes(p)?)
        .map_err(|e| e.to_string())?
        .lines()
        .map(|l| serde_json::from_str(l).map_err(|e| e.to_string()))
        .collect()
}
fn verify_hash(p: &str, expected: &str) -> R<()> {
    if hash(&bytes(p)?) != expected {
        return Err(format!("hash mismatch: {p}"));
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct S {
    first: bool,
    covered: bool,
    elapsed: f64,
    available: bool,
    attempted: bool,
    valid: bool,
}
fn classify(pred: &Value, case: &Value, expected: &[i32], policy: &Value) -> R<S> {
    let mut s = S {
        first: false,
        covered: false,
        elapsed: 0.,
        available: false,
        attempted: true,
        valid: false,
    };
    let Some(t) = pred
        .get("elapsed_ms")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x >= 0.)
    else {
        return Ok(s);
    };
    s.elapsed = t;
    s.available = pred
        .get("elapsed_available")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let cap = policy
        .get("max_pool")
        .and_then(Value::as_u64)
        .filter(|x| *x > 0)
        .ok_or("invalid cap")?;
    let pool = match pred.get("pool").and_then(Value::as_array) {
        Some(p) => p,
        None => return Ok(s),
    };
    if pool.is_empty() || pool.len() as u64 > cap {
        return Ok(s);
    }
    if let Some(d) = policy.get("deadline_ms") {
        let d = d
            .as_f64()
            .filter(|x| x.is_finite() && *x > 0.)
            .ok_or("invalid deadline")?;
        if !s.available || t > d {
            return Ok(s);
        }
    }
    let width = case
        .get("choices")
        .and_then(Value::as_array)
        .ok_or("choices")?
        .len();
    let mut unique = BTreeSet::new();
    let mut truth = Vec::new();
    for p in pool {
        let Some(mask) = p.as_str() else { return Ok(s) };
        if mask.len() != width
            || !mask.bytes().all(|c| c == b'0' || c == b'1')
            || !unique.insert(mask)
        {
            return Ok(s);
        }
        truth.push(domain(case, mask)? == expected)
    }
    s.valid = true;
    s.first = truth[0];
    s.covered = truth.iter().any(|v| *v);
    Ok(s)
}
fn sample(state: &mut u64, n: u64) -> usize {
    let limit = u64::MAX - u64::MAX % n;
    loop {
        *state = state.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = *state;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        x ^= x >> 31;
        if x < limit {
            return (x % n) as usize;
        }
    }
}
fn run() -> R<()> {
    let a: Vec<String> = env::args().collect();
    let dev = a.get(1).map(String::as_str) == Some("dev");
    let confirm = a.get(1).map(String::as_str) == Some("confirmation");
    if !(dev && a.len() == 10 || confirm && a.len() == 13) {
        return Err("usage: verify-outcome dev COHORT PUBLIC ORACLE PREDICTIONS POLICY BINDINGS GRADED REPORT | confirmation FREEZE FREEZE_SHA256 ORACLE PREDICTIONS POLICY BINDINGS GRADED AUDIT AUDIT_SHA AUDIT_DIR REPORT".into());
    }
    let (meta, public, oracle, pred, policy, bindings, graded, audit, report) = if dev {
        (
            &a[2],
            Some(a[3].as_str()),
            &a[4],
            &a[5],
            &a[6],
            &a[7],
            &a[8],
            None,
            &a[9],
        )
    } else {
        verify_hash(&a[2], &a[3])?;
        (
            &a[2],
            None,
            &a[4],
            &a[5],
            &a[6],
            &a[7],
            &a[8],
            Some(a[9].as_str()),
            &a[12],
        )
    };
    let m = jsonfile(meta)?;
    let b = jsonfile(bindings)?;
    let g = jsonfile(graded)?;
    for (p, k) in [
        (oracle, "oracle_sha256"),
        (pred, "predictions_sha256"),
        (policy, "policy_sha256"),
    ] {
        verify_hash(p, strval(&b, k)?)?
    }
    if let Some(p) = public {
        verify_hash(p, strval(&b, "public_sha256")?)?;
        if strval(&m, "public_sha256")? != strval(&b, "public_sha256")? {
            return Err("cohort public digest mismatch".into());
        }
    }
    let scores_path = strval(&g, "scores")?;
    let summary_path = strval(&g, "summary")?;
    verify_hash(scores_path, strval(&g, "scores_sha256")?)?;
    verify_hash(summary_path, strval(&g, "summary_sha256")?)?;
    if g.get("worker").is_some() {
        verify_hash(strval(&g, "worker")?, strval(&g, "worker_sha256")?)?
    }
    let pol = jsonfile(policy)?;
    let pmap = pol.as_object().ok_or("invalid policy")?;
    let arms: BTreeSet<String> = pmap.keys().cloned().collect();
    let challenger;
    let mut luna = None;
    let controls: Vec<String>;
    if dev {
        let declared = m
            .get("arms")
            .and_then(Value::as_array)
            .ok_or("cohort arms")?
            .iter()
            .map(|v| v.as_str().map(str::to_owned).ok_or("arm"))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if declared != arms || arms.len() != 19 {
            return Err("development arm mismatch".into());
        }
        challenger = "grammar-8".to_string();
        controls = arms.iter().filter(|x| *x != &challenger).cloned().collect();
    } else {
        if strval(&m, "schema")? != "violet/composite-confirmation-freeze/v1"
            || strval(&m, "decision")? != "advance"
        {
            return Err("freeze not advanced".into());
        }
        challenger = strval(&m, "chosen_arm")?.to_string();
        let list = m
            .get("controls")
            .and_then(Value::as_array)
            .ok_or("freeze controls")?;
        controls = list
            .iter()
            .map(|v| strval(v, "arm").map(str::to_owned))
            .collect::<R<_>>()?;
        let expected: BTreeSet<_> = std::iter::once(challenger.clone())
            .chain(controls.iter().cloned())
            .collect();
        if expected != arms
            || controls.len() + 1 != arms.len()
            || !controls.iter().any(|x| x == "luna-low")
        {
            return Err("confirmation arms or Luna mismatch".into());
        }
        for arm in &arms {
            let p = pol.get(arm).ok_or("policy arm")?;
            if arm == "luna-low" {
                if p.get("max_pool").and_then(Value::as_u64) != Some(1)
                    || p.get("deadline_ms").is_some()
                {
                    return Err("Luna policy mismatch".into());
                }
            } else if p
                .get("max_pool")
                .and_then(Value::as_u64)
                .is_none_or(|v| v == 0 || v > 8)
                || p.get("deadline_ms").and_then(Value::as_u64) != Some(5000)
            {
                return Err("local arm policy mismatch".into());
            }
        }
        luna = Some("luna-low");
        verify_hash(audit.unwrap(), &a[10])?;
        let audit = jsonfile(audit.unwrap())?;
        if strval(&audit, "freeze_sha256")? != a[3]
            || audit.get("cases").and_then(Value::as_u64) != Some(88)
            || audit
                .get("identity_and_projection_mismatches")
                .and_then(Value::as_u64)
                != Some(0)
            || audit.get("exclusion_collisions").and_then(Value::as_u64) != Some(0)
            || audit.get("all_81_points").and_then(Value::as_bool) != Some(true)
        {
            return Err("independent cohort audit missing or failed".into());
        }
    }
    let orows = rows(oracle)?;
    if confirm {
        let audit_report = jsonfile(audit.unwrap())?;
        let files = audit_report
            .get("files_sha256")
            .and_then(Value::as_object)
            .ok_or("audit file bindings")?;
        let mut audited = BTreeMap::new();
        for width in 3..=6 {
            let name = format!("{width}-oracle.jsonl");
            let p = Path::new(&a[11]).join(&name);
            let p = p.to_str().ok_or("invalid audited directory")?;
            verify_hash(
                p,
                files
                    .get(&name)
                    .and_then(Value::as_str)
                    .ok_or("missing audited oracle hash")?,
            )?;
            let block = rows(p)?;
            if block.len() != 22 {
                return Err("audited block size".into());
            }
            for row in block {
                let id = strval(&row, "id")?.to_owned();
                if audited.insert(id, row).is_some() {
                    return Err("duplicate audited oracle ID".into());
                }
            }
        }
        if audited.len() != orows.len() {
            return Err("audited oracle size mismatch".into());
        }
        for row in &orows {
            if audited.remove(strval(row, "id")?).as_ref() != Some(row) {
                return Err("combined oracle differs from audited cases".into());
            }
        }
        if !audited.is_empty() {
            return Err("unmatched audited cases".into());
        }
    }
    if let Some(public_path) = public {
        let public_rows = rows(public_path)?;
        let mut matched = BTreeMap::new();
        for row in public_rows {
            let id = strval(&row, "id")?.to_owned();
            if matched
                .insert(id, row.get("case").ok_or("public case")?.clone())
                .is_some()
            {
                return Err("duplicate public ID".into());
            }
        }
        for row in &orows {
            if matched.remove(strval(row, "id")?).as_ref() != row.get("case") {
                return Err("public and oracle projection mismatch".into());
            }
        }
        if !matched.is_empty() {
            return Err("unmatched public IDs".into());
        }
    }
    let observations = rows(scores_path)?;
    let predictions = rows(pred)?;
    let mut pm = BTreeMap::new();
    for p in &predictions {
        let key = (strval(p, "id")?.to_owned(), strval(p, "arm")?.to_owned());
        if !arms.contains(&key.1) || pm.insert(key, p).is_some() {
            return Err("duplicate or unexpected prediction".into());
        }
    }
    let mut om = BTreeMap::new();
    for o in &observations {
        if om.insert(strval(o, "id")?.to_owned(), o).is_some() {
            return Err("duplicate score".into());
        }
    }
    let expected_n = if dev { 16 } else { 88 };
    if orows.len() != expected_n
        || observations.len() != expected_n
        || predictions.len() != expected_n * arms.len()
    {
        return Err("case or complete attempt count mismatch".into());
    }
    let mut groups: BTreeMap<(usize, String), Vec<BTreeMap<String, S>>> = BTreeMap::new();
    let mut group_width = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut widths = BTreeMap::<usize, usize>::new();
    let mut totals = BTreeMap::new();
    for name in &arms {
        totals.insert(name.clone(), (0usize, 0usize, 0usize));
    }
    for o in &orows {
        let id = strval(o, "id")?;
        if !ids.insert(id.to_string()) {
            return Err("duplicate oracle ID".into());
        }
        let group = strval(o, "group")?;
        let case = o.get("case").ok_or("missing case")?;
        let w = case
            .get("choices")
            .and_then(Value::as_array)
            .ok_or("choices")?
            .len();
        if !(3..=6).contains(&w)
            || group_width
                .insert(group.to_owned(), w)
                .is_some_and(|old| old != w)
        {
            return Err("group stratum mismatch".into());
        }
        *widths.entry(w).or_default() += 1;
        let expected = o
            .get("expected")
            .and_then(Value::as_array)
            .ok_or("expected")?
            .iter()
            .map(|v| {
                v.as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or("bad expected".to_string())
            })
            .collect::<R<Vec<_>>>()?;
        if expected.len() != 81 {
            return Err("bad expected domain".into());
        }
        let actual = om.remove(id).ok_or("score missing")?;
        if strval(actual, "group")? != group
            || actual.get("slots").and_then(Value::as_u64) != Some(w as u64)
        {
            return Err("score identity mismatch".into());
        }
        let output = actual
            .get("arms")
            .and_then(Value::as_object)
            .ok_or("score arms")?;
        if output.len() != arms.len() {
            return Err("score arms mismatch".into());
        }
        let mut all = BTreeMap::new();
        for name in &arms {
            let source = pm
                .remove(&(id.to_owned(), name.clone()))
                .ok_or("missing attempted output")?;
            let s = classify(source, case, &expected, pol.get(name).ok_or("policy arm")?)?;
            let got = output.get(name).ok_or("missing result")?;
            if got.get("first").and_then(Value::as_bool) != Some(s.first)
                || got.get("covered").and_then(Value::as_bool) != Some(s.covered)
                || got.get("valid").and_then(Value::as_bool) != Some(s.valid)
                || got.get("attempted").and_then(Value::as_bool) != Some(true)
                || got.get("elapsed_available").and_then(Value::as_bool) != Some(s.available)
                || got.get("elapsed_ms").and_then(Value::as_f64) != Some(s.elapsed)
            {
                return Err(format!("producer result mismatch for {name}"));
            }
            let total = totals.get_mut(name).unwrap();
            total.0 += usize::from(s.first);
            total.1 += usize::from(s.covered);
            total.2 += usize::from(!s.valid);
            all.insert(name.clone(), s);
        }
        groups.entry((w, group.to_owned())).or_default().push(all);
    }
    if !pm.is_empty()
        || !om.is_empty()
        || widths != (3..=6).map(|w| (w, if dev { 4 } else { 22 })).collect()
    {
        return Err("unpaired rows or wrong width counts".into());
    }
    if dev {
        let set = m
            .get("ids")
            .and_then(Value::as_array)
            .ok_or("cohort IDs")?
            .iter()
            .map(|v| v.as_str().map(str::to_owned).ok_or("cohort id"))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if set != ids {
            return Err("cohort ID mismatch".into());
        }
    }
    let summary = jsonfile(summary_path)?;
    if strval(&summary, "oracle_sha256")? != hash(&bytes(oracle)?)
        || strval(&summary, "predictions_sha256")? != hash(&bytes(pred)?)
        || strval(&summary, "policy_sha256")? != hash(&bytes(policy)?)
    {
        return Err("summary input digest mismatch".into());
    }
    for (arm, (first, coverage, failed)) in &totals {
        let v = summary
            .get("arms")
            .and_then(|x| x.get(arm))
            .ok_or("summary arm")?;
        if v.get("first").and_then(Value::as_u64) != Some(*first as u64)
            || v.get("coverage").and_then(Value::as_u64) != Some(*coverage as u64)
            || v.get("failed_outputs").and_then(Value::as_u64) != Some(*failed as u64)
            || v.get("n").and_then(Value::as_u64) != Some(expected_n as u64)
        {
            return Err("summary mismatch".into());
        }
        let actual = v
            .get("conditional_selection")
            .ok_or("missing conditional selection")?;
        if *coverage == 0 {
            if !actual.is_null() {
                return Err("invalid conditional selection".into());
            }
        } else if actual
            .as_f64()
            .is_none_or(|x| (x - *first as f64 / *coverage as f64).abs() > 1e-12)
        {
            return Err("conditional selection mismatch".into());
        }
    }
    let mut comparisons = serde_json::Map::new();
    for control in &controls {
        let mut rescue = 0i64;
        let mut loss = 0i64;
        let mut coverage_rescue = 0i64;
        let mut coverage_loss = 0i64;
        let mut strata: BTreeMap<usize, Vec<&Vec<BTreeMap<String, S>>>> = BTreeMap::new();
        for ((w, _), cases) in &groups {
            strata.entry(*w).or_default().push(cases);
            for c in cases {
                coverage_rescue += i64::from(c[&challenger].covered && !c[control].covered);
                coverage_loss += i64::from(!c[&challenger].covered && c[control].covered);
                rescue += i64::from(c[&challenger].first && !c[control].first);
                loss += i64::from(!c[&challenger].first && c[control].first)
            }
        }
        let mut state = 0x53994b5bu64;
        let mut draws = Vec::with_capacity(20000);
        for _ in 0..20000 {
            let (mut delta, mut count) = (0i64, 0);
            for gs in strata.values() {
                for _ in 0..gs.len() {
                    for row in gs[sample(&mut state, gs.len() as u64)] {
                        delta += i64::from(row[&challenger].first) - i64::from(row[control].first);
                        count += 1
                    }
                }
            }
            draws.push(delta as f64 / count as f64)
        }
        draws.sort_by(f64::total_cmp);
        let gain = (rescue - loss) as f64 / expected_n as f64;
        let lower = draws[499];
        let c = json!({"rescues":rescue,"losses":loss,"coverage_rescues":coverage_rescue,"coverage_losses":coverage_loss,"gain":gain,"paired_95_lower":lower,"gain_at_least_5pp":gain>=0.05,"lower_positive":lower>0.0,"passes_both":gain>=0.05&&lower>0.0});
        if !dev {
            let producer = summary
                .get("contrasts")
                .and_then(|x| x.get(control))
                .ok_or("required contrast missing")?;
            for (key, value) in [
                ("rescues", rescue as f64),
                ("losses", loss as f64),
                ("gain", gain),
                ("paired_group_bootstrap_95_lower", lower),
                ("paired_group_bootstrap_95_upper", draws[19499]),
            ] {
                if producer
                    .get(key)
                    .and_then(Value::as_f64)
                    .is_none_or(|x| (x - value).abs() > 1e-12)
                {
                    return Err("summary contrast mismatch".into());
                }
            }
        }
        comparisons.insert(control.clone(), c);
    }
    let no_fail = totals.values().all(|x| x.2 == 0);
    let claims = json!({"luna":luna.and_then(|name|comparisons.get(name)).cloned(),"all_required":!dev&&no_fail&&comparisons.values().all(|x|x["passes_both"]==true),"luna_claim":luna.is_some_and(|name|totals[&challenger].2==0 && totals[name].2==0 && comparisons[name]["passes_both"]==true),"zero_failed_outputs":no_fail});
    let out = json!({"schema":1,"scope":if dev{"development replay"}else{"confirmation replay"},"meta_sha256":hash(&bytes(meta)?),"oracle_sha256":hash(&bytes(oracle)?),"predictions_sha256":hash(&bytes(pred)?),"policy_sha256":hash(&bytes(policy)?),"bindings_sha256":hash(&bytes(bindings)?),"graded_sha256":hash(&bytes(graded)?),"audit_sha256":if confirm{Some(hash(&bytes(audit.unwrap())?))}else{None},"audited_directory":if confirm{Some(a[11].clone())}else{None},"producer_results_sha256":hash(&bytes(scores_path)?),"producer_summary_sha256":hash(&bytes(summary_path)?),"cases":expected_n,"arms":arms,"first_coverage_failures":totals,"challenger":challenger,"comparisons":comparisons,"claims":claims});
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(report)
        .map_err(|e| e.to_string())?;
    writeln!(f, "{}", serde_json::to_string_pretty(&out).unwrap()).map_err(|e| e.to_string())?;
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("verify-outcome: {e}");
        std::process::exit(1)
    }
}
