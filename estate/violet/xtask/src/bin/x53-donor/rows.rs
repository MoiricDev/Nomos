use clap::{Parser, ValueEnum};
use serde::Serialize;
use serde_json::Value;
use std::{error::Error, path::PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
#[derive(Clone, Copy, ValueEnum)]
pub enum Split {
    Train,
    Dev,
}
impl Split {
    pub fn name(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Dev => "dev",
        }
    }
}
#[derive(Parser)]
#[command(about = "Create paired BARB/Rohobaum donor rows from official SGD")]
pub struct Args {
    #[arg(long)]
    pub source: PathBuf,
    #[arg(long)]
    pub output: PathBuf,
    #[arg(long, value_enum)]
    pub split: Split,
    #[arg(long)]
    pub per_service: usize,
    #[arg(long, default_value_t = false)]
    pub include_rare: bool,
}
#[derive(Clone, Serialize)]
pub struct Row {
    pub dialogue: String,
    pub turn: usize,
    pub workflow: String,
    pub action: String,
    pub past_actions: Vec<String>,
    pub context: String,
    pub future: [String; 2],
}
#[derive(Serialize)]
pub struct Trace {
    pub dialogue: String,
    pub turn: usize,
    pub service: String,
    pub method: String,
    pub result_count: usize,
    pub goal_1_active: bool,
    pub goal_3_active: Option<bool>,
    pub barb_3_has_results: Option<bool>,
}
fn s(v: &Value) -> Option<&str> {
    v.as_str()
}
fn id(d: &Value) -> Result<String> {
    Ok(d.get("dialogue_id")
        .and_then(s)
        .or_else(|| d.get("dialogue_id").and_then(Value::as_i64).map(|_| ""))
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            d.get("dialogue_id")
                .and_then(Value::as_i64)
                .map(|n| n.to_string())
        })
        .ok_or("missing/invalid dialogue_id")?)
}
fn frames(t: &Value) -> &[Value] {
    t.get("frames")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
fn service(f: &Value) -> Option<&str> {
    f.get("service").and_then(s)
}
fn active(f: &Value) -> bool {
    f.pointer("/state/active_intent")
        .and_then(s)
        .is_some_and(|x| x != "NONE" && !x.is_empty())
}
fn call(f: &Value) -> Option<(&str, &str)> {
    let c = f.get("service_call")?;
    let m = c
        .get("method")
        .and_then(s)
        .or_else(|| c.get("method_name").and_then(s))?;
    Some((service(f)?, m))
}
fn count(f: &Value) -> usize {
    f.get("service_results")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}
fn is_user(t: &Value) -> bool {
    t.get("speaker").and_then(s) == Some("USER")
}
fn eligible(ts: &[Value], i: usize, svc: &str) -> bool {
    ts.iter()
        .skip(i + 1)
        .any(|t| is_user(t) && frames(t).iter().any(|f| service(f) == Some(svc)))
}
fn report_count(ts: &[Value], i: usize, svc: &str) -> usize {
    frames(&ts[i])
        .iter()
        .find(|f| service(f) == Some(svc))
        .map_or(0, count)
}
fn goal_after(ts: &[Value], i: usize, svc: &str, n: usize) -> Option<bool> {
    ts.iter()
        .skip(i + 1)
        .filter(|t| is_user(t))
        .filter_map(|t| frames(t).iter().find(|f| service(f) == Some(svc)))
        .nth(n - 1)
        .map(active)
}
fn call_status_after(ts: &[Value], i: usize, svc: &str, n: usize) -> Option<bool> {
    ts.iter()
        .skip(i + 1)
        .filter_map(|t| {
            frames(t)
                .iter()
                .find(|f| call(f).is_some_and(|(s, _)| s == svc))
        })
        .nth(n - 1)
        .map(|f| count(f) > 0)
}
fn text_prefix(ts: &[Value], end: usize) -> String {
    let v: Vec<String> = ts
        .iter()
        .take(end)
        .filter_map(|t| {
            let sp = t.get("speaker").and_then(s)?;
            let u = t.get("utterance").and_then(s)?;
            Some(format!("{}: {}", sp.to_ascii_lowercase(), u))
        })
        .collect();
    if v.is_empty() {
        "[start of conversation]".into()
    } else {
        v.join("\n")
    }
}
fn current_query(f: &Value) -> String {
    let params = f
        .get("service_call")
        .and_then(|c| c.get("parameters"))
        .cloned()
        .unwrap_or(Value::Null);
    format!("{}", params)
}
pub fn dialogue_rows(d: &Value, split: &str) -> Result<Option<(Row, Row, Trace)>> {
    let did = format!("{}:{}", split, id(d)?);
    let ts = d
        .get("turns")
        .and_then(Value::as_array)
        .ok_or("missing turns")?;
    for (i, t) in ts.iter().enumerate() {
        if t.get("speaker").and_then(s) != Some("SYSTEM") {
            continue;
        }
        let cs: Vec<_> = frames(t).iter().filter_map(call).collect();
        if cs.len() != 1 {
            continue;
        }
        let (svc, method) = cs[0];
        if !eligible(ts, i, svc) {
            continue;
        }
        let f = frames(t).iter().find(|f| call(f).is_some()).unwrap();
        let n = report_count(ts, i, svc);
        let g1 = goal_after(ts, i, svc, 1);
        let g3 = goal_after(ts, i, svc, 3);
        let call3 = call_status_after(ts, i, svc, 3);
        let later: Vec<_> = ts
            .iter()
            .skip(i + 1)
            .filter(|x| is_user(x) && frames(x).iter().any(|z| service(z) == Some(svc)))
            .collect();
        if later.is_empty() {
            continue;
        }
        let status = if n > 0 {
            "returned results"
        } else {
            "returned no results"
        };
        let wf = svc.to_owned();
        let bart = Row {
            dialogue: did.clone(),
            turn: i,
            workflow: wf.clone(),
            action: method.into(),
            past_actions: vec![],
            context: format!(
                "{}\nCALL {} {} parameters={}",
                text_prefix(ts, i),
                svc,
                method,
                current_query(f)
            ),
            future: [
                format!("service {}", status),
                call3
                    .map(|v| {
                        if v {
                            "service returned results"
                        } else {
                            "service returned no results"
                        }
                        .to_owned()
                    })
                    .unwrap_or_default(),
            ],
        };
        let report = format!("BARB observed: {} {} returned {} records", svc, method, n);
        let roh = Row {
            dialogue: did.clone(),
            turn: i,
            workflow: wf,
            action: "receive-report".into(),
            past_actions: vec![],
            context: format!("{}\n{}", text_prefix(ts, i), report),
            future: [
                if g1.unwrap_or(false) {
                    "user goal active"
                } else {
                    "user goal inactive"
                }
                .into(),
                g3.map(|v| {
                    if v {
                        "user goal active"
                    } else {
                        "user goal inactive"
                    }
                    .to_owned()
                })
                .unwrap_or_default(),
            ],
        };
        return Ok(Some((
            bart,
            roh,
            Trace {
                dialogue: did,
                turn: i,
                service: svc.into(),
                method: method.into(),
                result_count: n,
                goal_1_active: g1.unwrap_or(false),
                goal_3_active: g3,
                barb_3_has_results: call3,
            },
        )));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn withholds_current_and_future_gold_and_namespaces_ids() {
        let d = serde_json::json!({"dialogue_id":"1_00000","turns":[
            {"speaker":"USER","utterance":"find it","frames":[{"service":"S","state":{"active_intent":"Find"}}]},
            {"speaker":"SYSTEM","utterance":"SECRET CURRENT RESULTS","frames":[{"service":"S","service_call":{"method":"Lookup","parameters":{"q":"abc"}},"service_results":[]}]},
            {"speaker":"USER","utterance":"thanks","frames":[{"service":"S","state":{"active_intent":"NONE"}}]}
        ]});
        let (b, r, t) = dialogue_rows(&d, "train").unwrap().unwrap();
        assert_eq!(b.dialogue, "train:1_00000");
        assert_eq!(r.dialogue, b.dialogue);
        assert_eq!(b.turn, 1);
        assert_eq!(b.future, ["service returned no results", ""]);
        assert_eq!(b.action, "Lookup");
        assert_eq!(r.action, "receive-report");
        assert_eq!(r.future, ["user goal inactive", ""]);
        assert!(!b.context.contains("SECRET"));
        assert!(!r.context.contains("SECRET"));
        assert!(!r.context.contains("service_results"));
        assert_eq!(t.barb_3_has_results, None);
        let (_, dev, _) = dialogue_rows(&d, "dev").unwrap().unwrap();
        assert_eq!(dev.dialogue, "dev:1_00000");
    }
}
