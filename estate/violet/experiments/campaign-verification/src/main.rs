//! Independent aggregate-only replay of private Rust repair rows.
use serde_json::Value;
use std::{env, fs, process};
use sha2::{Digest, Sha256};
use violet_campaign_verification::{domain, evaluate};
mod graph_check;

fn verify(path: &str) -> Result<(), String> {
    let data = fs::read_to_string(path).map_err(|_| "cannot read input")?;
    let rows: Vec<Value> = match serde_json::from_str::<Vec<Value>>(&data) {
        Ok(rows) => rows,
        Err(_) => data.lines().map(|line| serde_json::from_str(line).map_err(|_| "invalid JSONL".to_string())).collect::<Result<_,_>>()?,
    };
    let mut bad = 0usize;
    let mut ambiguous = 0usize;
    let mut assignments = 0usize;
    for row in &rows {
        if check_row(row).map(|(a, n)| { ambiguous += usize::from(a); assignments += n; }).is_err() { bad += 1; }
    }
    println!("{{\"rows\":{},\"assignments\":{},\"ambiguous_rows\":{},\"invalid_rows\":{}}}", rows.len(), assignments, ambiguous, bad);
    if bad != 0 { return Err("repair verification failed".into()); }
    Ok(())
}
fn check_row(row: &Value) -> Result<(bool, usize), String> {
    let case = row.get("case").ok_or("missing case")?;
    let n = case.get("choices").and_then(Value::as_array).ok_or("missing choices")?.len();
    if !(3..=6).contains(&n) { return Err("invalid slot count".into()); }
    let expected: Vec<i32> = row.get("expected").and_then(Value::as_array).ok_or("missing expected")?.iter()
        .map(|v| v.as_i64().and_then(|i| i32::try_from(i).ok()).ok_or("bad expected"))
        .collect::<Result<_, _>>()?;
    if expected.len() != 81 { return Err("bad domain length".into()); }
    let mut computed = Vec::new();
    for i in 0..(1usize << n) {
        let bits = format!("{i:0n$b}");
        if domain(case, &bits)? == expected { computed.push(bits); }
    }
    let supplied: Vec<&str> = row.get("valid_bits").and_then(Value::as_array).ok_or("missing valid bits")?.iter()
        .map(|v| v.as_str().ok_or("bad valid bits")) .collect::<Result<_, _>>()?;
    let computed_refs: Vec<&str> = computed.iter().map(String::as_str).collect();
    if computed_refs != supplied || computed.is_empty() { return Err("valid mask mismatch".into()); }
    let original = row.get("original_bits").and_then(Value::as_str).ok_or("missing original bits")?;
    if !computed_refs.contains(&original) { return Err("original not valid".into()); }
    let examples = case.get("public_examples").and_then(Value::as_array).ok_or("missing examples")?;
    if examples.len() != 4 { return Err("bad examples".into()); }
    for e in examples {
        let x = e.get("x").and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok()).ok_or("bad x")?;
        let y = e.get("y").and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok()).ok_or("bad y")?;
        let val = e.get("value").and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok()).ok_or("bad value")?;
        if !(-4..=4).contains(&x) || !(-4..=4).contains(&y) || evaluate(case, original, x, y)? != val { return Err("public example mismatch".into()); }
    }
    Ok((computed.len() > 1, 1usize << n))
}
fn golden(public_path: &str, oracle_path: &str, checks_path: &str) -> Result<(), String> {
    let parse = |p: &str| -> Result<Vec<Value>,String> {
        fs::read_to_string(p).map_err(|_| "cannot read golden")?.lines()
            .map(|l|serde_json::from_str(l).map_err(|_| "bad golden JSONL".to_string())).collect()
    };
    let public=parse(public_path)?; let oracle=parse(oracle_path)?; let checks=parse(checks_path)?;
    let valid: std::collections::HashMap<String,Vec<String>> = oracle.iter().map(|r| {
        let id=r.get("id").and_then(Value::as_str).ok_or("missing golden oracle id")?.to_string();
        let bits=r.get("valid_bits").and_then(Value::as_array).ok_or("missing golden oracle masks")?.iter().map(|v|v.as_str().map(str::to_string).ok_or("invalid golden mask".to_string())).collect::<Result<Vec<_>,_>>()?;
        Ok((id,bits))
    }).collect::<Result<_,String>>()?;
    let mut cases=std::collections::HashMap::new();
    for row in public { let id=row.get("id").and_then(Value::as_str).ok_or("missing golden id")?.to_string();
        if cases.insert(id,row.get("case").ok_or("missing golden case")?.clone()).is_some(){return Err("duplicate golden id".into())} }
    let mut seen=std::collections::HashSet::new();
    for row in &checks {
        let id=row.get("id").and_then(Value::as_str).ok_or("missing check id")?;
        let bits=row.get("bits").and_then(Value::as_str).ok_or("missing check bits")?;
        if !seen.insert((id.to_string(),bits.to_string())) {return Err("duplicate golden check".into())}
        let case=cases.get(id).ok_or("unknown golden id")?;
        let values=domain(case,bits)?;
        let mut hash=Sha256::new();
        for v in values {hash.update(format!("{v}\n").as_bytes());}
        let actual=format!("{:x}",hash.finalize());
        if row.get("actual_sha256").and_then(Value::as_str)!=Some(actual.as_str()){return Err("golden compiler digest mismatch".into())}
        let expected_status=if valid.get(id).ok_or("missing golden oracle")?.iter().any(|b|b==bits){"match"}else{"mismatch"};
        if row.get("status").and_then(Value::as_str)!=Some(expected_status){return Err("golden status mismatch".into())}
    }
    if cases.len()!=3 || checks.len()!=24 || cases.values().any(|c|c.get("choices").and_then(Value::as_array).is_none_or(|v|v.len()!=3)) {return Err("incomplete golden checks".into())}
    println!("{{\"golden_cases\":{},\"golden_assignment_digests_matched\":{}}}",cases.len(),checks.len());
    Ok(())
}
fn behavior(oracle_path: &str, out_path: &str) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let data=fs::read_to_string(oracle_path).map_err(|_| "read oracle")?;
    let mut map=std::collections::BTreeMap::new();
    for line in data.lines() {
        let row:Value=serde_json::from_str(line).map_err(|_| "bad oracle JSONL")?;
        let id=row.get("id").and_then(Value::as_str).ok_or("missing id")?;
        let case=row.get("case").ok_or("missing case")?;
        let n=case.get("choices").and_then(Value::as_array).ok_or("missing choices")?.len();
        if !(3..=6).contains(&n) {return Err("slot count".into())}
        let mut tables=std::collections::BTreeSet::new();
        for i in 0..(1usize<<n) {tables.insert(domain(case,&format!("{i:0n$b}"))?);}
        let bytes=serde_json::to_vec(&tables).map_err(|_| "serialize tables")?;
        if map.insert(id.to_string(),format!("{:x}",Sha256::digest(bytes))).is_some(){return Err("duplicate id".into())}
    }
    let mut f=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(out_path).map_err(|_|"create digest archive")?;
    serde_json::to_writer(&mut f,&map).map_err(|_|"write digest archive")?;
    f.write_all(b"\n").map_err(|_|"write digest archive")?;
    println!("{{\"behavior_digests\":{}}}",map.len());
    Ok(())
}
fn public_mismatches(public_path:&str, mismatch_path:&str)->Result<(),String>{
    let read_rows=|p:&str|->Result<Vec<Value>,String>{fs::read_to_string(p).map_err(|_|"read JSONL")?.lines().map(|l|serde_json::from_str(l).map_err(|_|"invalid JSONL".to_string())).collect()};
    let rows=read_rows(public_path)?;let expected=read_rows(mismatch_path)?;
    if rows.len()!=expected.len(){return Err("public counts".into())}
    let mut masks=0usize;
    for (r,e) in rows.iter().zip(expected.iter()) {
        if r.get("id")!=e.get("id"){return Err("public order".into())}
        let case=r.get("case").ok_or("missing case")?;
        let encoded=serde_json::to_vec(case).map_err(|_|"encode case")?;
        let digest=format!("{:x}",Sha256::digest(encoded));
        if e.get("projection_sha256").and_then(Value::as_str)!=Some(digest.as_str()){return Err("public projection hash".into())}
        let n=case.get("choices").and_then(Value::as_array).ok_or("missing choices")?.len();
        if !(3..=6).contains(&n){return Err("invalid choice count".into())}
        let examples=case.get("public_examples").and_then(Value::as_array).ok_or("missing examples")?;
        if examples.len()!=4{return Err("bad examples".into())}
        let recorded=e.get("mismatches").and_then(Value::as_object).ok_or("missing mismatches")?;
        if recorded.len()!=1<<n{return Err("incomplete masks".into())}
        for i in 0..(1usize<<n){
            let bits=format!("{i:0n$b}");let mut errors=0;
            for x in examples {
                let number=|k:&str|->Result<i32,String>{x.get(k).and_then(Value::as_i64).and_then(|v|i32::try_from(v).ok()).ok_or("bad example integer".into())};
                errors+=usize::from(evaluate(case,&bits,number("x")?,number("y")?)?!=number("value")?);
            }
            if recorded.get(&bits).and_then(Value::as_u64)!=Some(errors as u64){return Err("public mismatch count differs".into())} masks+=1;
        }
    }
    println!("{{\"public_cases\":{},\"assignment_mismatch_counts_matched\":{}}}",rows.len(),masks);Ok(())
}
fn main() {
    let args: Vec<String> = env::args().collect();
    let outcome = if args.len() == 3 && args[1] == "repair" { verify(&args[2]) }
        else if args.len() == 4 && args[1] == "behavior" { behavior(&args[2],&args[3]) }
        else if args.len() == 4 && args[1] == "public-mismatches" { public_mismatches(&args[2],&args[3]) }
        else if args.len() == 5 && args[1] == "golden" { golden(&args[2],&args[3],&args[4]) }
        else if args.len() == 6 && args[1] == "graph" { graph_check::run(&args[2],&args[3],&args[4],&args[5]) }
        else { eprintln!("usage: verifier repair PRIVATE_JSON_ARRAY | graph TRAIN_PLAN TRAIN_PUBLIC DEV_PLAN DEV_PUBLIC"); process::exit(2); };
    if let Err(e) = outcome { eprintln!("{e}"); process::exit(1); }
}
