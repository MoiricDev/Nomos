mod arc;
mod clevr;
mod cogs;
mod pixels;

use serde_json::{Value, json};
use std::io::{self, Read};

fn words(value: &Value) -> Option<Vec<&str>> {
    if let Some(sentence) = value.as_str() {
        return Some(sentence.split_ascii_whitespace().collect());
    }
    value
        .get("tokens")?
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = String::new();
    io::stdin().take(32 * 1024 + 1).read_to_string(&mut input)?;
    if input.len() > 32 * 1024 {
        return Err("request exceeds 32 KiB".into());
    }
    let request: Value = serde_json::from_str(&input)?;
    let id = request
        .get("id")
        .and_then(Value::as_str)
        .ok_or("missing id")?;
    let case = &request["case"];
    let arm = case["arm"].as_str().ok_or("missing arm")?;
    let on = matches!(arm, "flat_on" | "structured_on");
    let general = arm == "general_control";
    if !on && !general && !matches!(arm, "flat_off" | "structured_off") {
        return Err("unknown arm".into());
    }
    let evidence = &case["evidence"];
    let result = match case["dataset"].as_str() {
        Some("conceptarc") => arc::solve(evidence, on, general),
        Some("cogs") => cogs::solve(evidence, on, general),
        Some("cogent_oracle_scene") => clevr::solve(evidence, on, general, false),
        Some("cogent_raw_image") => clevr::solve(evidence, on, general, true),
        _ => return Err("unknown dataset".into()),
    };
    let (program, prediction) = result.unwrap_or((Value::Null, Value::Null));
    let status = match (program.is_null(), prediction.is_null()) {
        (true, true) => "abstained",
        (false, true) => "invalid_program",
        _ => "answered",
    };
    println!(
        "{}",
        json!({"id":id,"status":status,"prediction":prediction,"program":program})
    );
    Ok(())
}
