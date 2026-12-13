#![forbid(unsafe_code)]
use clap::{Parser, ValueEnum};
use serde::Serialize;
use serde_json::Value;
use std::{
    error::Error,
    io::{self, Read, Write},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Split {
    Train,
    Dev,
    Test,
}
impl Split {
    fn key(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Dev => "dev",
            Self::Test => "test",
        }
    }
}

#[derive(Parser)]
#[command(about = "Export a bounded published ABCD v1.1 split as action-turn JSONL")]
struct Args {
    #[arg(long, value_enum)]
    split: Split,
    /// Required maximum number of conversations consumed from the selected split.
    #[arg(long)]
    cap: usize,
}

#[derive(Debug, Serialize)]
struct Row {
    dialogue: String,
    turn: usize,
    workflow: String,
    action: String,
    past_actions: Vec<String>,
    context: String,
    future: [String; 2],
}

fn string(v: &Value, what: &str) -> Result<String> {
    v.as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{what} must be a string").into())
}

fn export_conversation(c: &Value) -> Result<Vec<Row>> {
    let id = c.get("convo_id").ok_or("missing convo_id")?;
    let dialogue = match id {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return Err("convo_id must be string or number".into()),
    };
    let original = c
        .get("original")
        .and_then(Value::as_array)
        .ok_or("missing original array")?;
    let delexed = c
        .get("delexed")
        .and_then(Value::as_array)
        .ok_or("missing delexed array")?;
    if original.len() != delexed.len() {
        return Err(format!("{dialogue}: original/delexed length mismatch").into());
    }
    let workflow = string(
        c.get("scenario")
            .and_then(|s| s.get("flow"))
            .ok_or("missing scenario.flow")?,
        "scenario.flow",
    )?;
    let mut utterances: Vec<(String, String)> = Vec::new();
    let mut actions: Vec<String> = Vec::new();
    let mut rows = Vec::new();
    for (i, (o, d)) in original.iter().zip(delexed).enumerate() {
        let pair = o
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or("original item must be [speaker,text]")?;
        let speaker = string(&pair[0], "original speaker")?;
        let text = string(&pair[1], "original text")?;
        let ds = string(
            d.get("speaker").ok_or("missing delexed speaker")?,
            "delexed speaker",
        )?;
        if ds != speaker {
            return Err(format!("{dialogue} turn {i}: speaker alignment mismatch").into());
        }
        let targets = d
            .get("targets")
            .and_then(Value::as_array)
            .filter(|a| a.len() >= 3)
            .ok_or("missing action targets")?;
        if speaker == "action" {
            let action = string(&targets[2], "delexed action target")?;
            if action.is_empty() {
                return Err("empty action target".into());
            }
            let context = if utterances.is_empty() {
                "[start of conversation]".to_owned()
            } else {
                utterances
                    .iter()
                    .map(|(speaker, text)| format!("{speaker}: {text}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let mut observed = Vec::new();
            for item in original.iter().skip(i + 1) {
                let p = item
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or("original item must be [speaker,text]")?;
                let next_speaker = string(&p[0], "speaker")?;
                if next_speaker != "action" {
                    observed.push(string(&p[1], "text")?);
                    if observed.len() == 3 {
                        break;
                    }
                }
            }
            let h3 = if observed.len() == 3 {
                observed.join(" ")
            } else {
                String::new()
            };
            rows.push(Row {
                dialogue: dialogue.clone(),
                turn: i,
                workflow: workflow.clone(),
                action,
                past_actions: actions.clone(),
                context,
                future: [text.clone(), h3],
            });
            actions.push(string(&targets[2], "delexed action target")?);
            utterances.push(("action_response".into(), text));
        } else {
            utterances.push((speaker, text));
        }
    }
    Ok(rows)
}

fn run(args: Args, input: &[u8], out: &mut impl Write) -> Result<usize> {
    if args.cap == 0 {
        return Err("--cap must be greater than zero".into());
    }
    let root: Value = serde_json::from_slice(input)?;
    let conversations = root
        .get(args.split.key())
        .and_then(Value::as_array)
        .ok_or("selected split missing or malformed")?;
    let mut count = 0;
    for c in conversations.iter().take(args.cap) {
        for row in export_conversation(c)? {
            serde_json::to_writer(&mut *out, &row)?;
            out.write_all(b"\n")?;
            count += 1;
        }
    }
    Ok(count)
}

fn main() -> Result<()> {
    let args = Args::parse();
    let mut input = Vec::new();
    io::stdin().read_to_end(&mut input)?;
    let count = run(args, &input, &mut io::stdout().lock())?;
    eprintln!("exported {count} action rows");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        serde_json::json!({"train":[{"convo_id":7,"scenario":{"flow":"policy_flow","secret":"DO_NOT_LEAK"},"original":[["customer","hello"],["action","response one"],["customer","result one"],["agent","result two"],["customer","result three"],["action","response two"]],"delexed":[{"speaker":"customer","targets":["flow",null,null]},{"speaker":"action","targets":["flow","take_action","act-a"]},{"speaker":"customer","targets":["flow",null,null]},{"speaker":"agent","targets":["flow",null,null]},{"speaker":"customer","targets":["flow",null,null]},{"speaker":"action","targets":["flow","take_action","act-b"]}] }]})
    }
    #[test]
    fn rows_align_and_targets_do_not_leak() {
        let rows = export_conversation(&fixture()["train"][0]).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].turn, 1);
        assert_eq!(rows[0].context, "customer: hello");
        assert_eq!(rows[0].action, "act-a");
        assert_eq!(
            rows[0].future,
            ["response one", "result one result two result three"]
        );
        assert_eq!(rows[1].past_actions, ["act-a"]);
        assert_eq!(
            rows[1].context,
            "customer: hello\naction_response: response one\ncustomer: result one\nagent: result two\ncustomer: result three"
        );
        assert_eq!(rows[1].future[1], "");
        let encoded = serde_json::to_string(&rows[0]).unwrap();
        assert!(!encoded.contains("DO_NOT_LEAK"));
        assert!(!rows[0].future[1].contains("act-a"));
    }
    #[test]
    fn split_and_cap_are_explicit() {
        let mut out = Vec::new();
        assert!(
            run(
                Args {
                    split: Split::Train,
                    cap: 0
                },
                b"{}",
                &mut out
            )
            .is_err()
        );
        assert!(
            run(
                Args {
                    split: Split::Dev,
                    cap: 1
                },
                fixture().to_string().as_bytes(),
                &mut out
            )
            .is_err()
        );
        assert!(
            run(
                Args {
                    split: Split::Train,
                    cap: 1
                },
                fixture().to_string().as_bytes(),
                &mut out
            )
            .is_ok()
        );
    }
    #[test]
    fn rejects_misaligned_records() {
        let mut c = fixture()["train"][0].clone();
        c["delexed"][0]["speaker"] = Value::String("agent".into());
        assert!(export_conversation(&c).is_err());
    }
}
