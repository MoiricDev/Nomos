//! Project previously verified native requests and replies into typed JSONL.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Write},
    path::Path,
};

type Outcome<T> = Result<T, Box<dyn Error>>;

#[derive(Serialize)]
struct Request {
    id: String,
    case: Value,
}

#[derive(Serialize)]
struct Reply {
    id: String,
    prediction: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperatorCase {
    id: String,
    prefix: String,
    suffix: String,
    choices: [String; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperatorReply {
    id: String,
    operator: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepairRequest {
    id: String,
    case: RepairCase,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RepairCase {
    template: String,
    choices: Vec<[String; 2]>,
    public_examples: Vec<Example>,
    ast: Value,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Example {
    x: i32,
    y: i32,
    value: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PoolReply {
    id: String,
    arm: String,
    #[serde(rename = "elapsed_ms")]
    _elapsed_ms: f64,
    pool: Vec<String>,
}

fn rows<T: DeserializeOwned>(path: &str) -> Outcome<Vec<T>> {
    BufReader::new(File::open(path)?)
        .lines()
        .enumerate()
        .map(|(index, line)| {
            serde_json::from_str(&line?)
                .map_err(|error| format!("{path}:{}: {error}", index + 1).into())
        })
        .collect()
}

fn write_rows<T: Serialize>(path: &Path, records: &[T]) -> Outcome<()> {
    let mut writer = BufWriter::new(File::create_new(path)?);
    for record in records {
        serde_json::to_writer(&mut writer, record)?;
        writer.write_all(b"\n")?;
    }
    writer.flush()?;
    Ok(())
}

fn by_id<T>(values: impl IntoIterator<Item = (String, T)>) -> Outcome<BTreeMap<String, T>> {
    let mut result = BTreeMap::new();
    for (id, value) in values {
        if result.insert(id.clone(), value).is_some() {
            return Err(format!("duplicate reply {id}").into());
        }
    }
    Ok(result)
}

fn paired<I, O>(
    cases: impl IntoIterator<Item = (String, I)>,
    mut replies: BTreeMap<String, O>,
    project: impl Fn(I, O) -> Outcome<(Value, Value)>,
) -> Outcome<(Vec<Request>, Vec<Reply>)> {
    let mut requests = Vec::new();
    let mut predictions = Vec::new();
    for (id, case) in cases {
        let native = replies
            .remove(&id)
            .ok_or_else(|| format!("missing reply for {id}"))?;
        let (case, prediction) = project(case, native)?;
        requests.push(Request {
            id: id.clone(),
            case,
        });
        predictions.push(Reply { id, prediction });
    }
    if requests.is_empty() || !replies.is_empty() {
        return Err("empty input or replies without matching requests".into());
    }
    Ok((requests, predictions))
}

fn operators(input: &str, output: &str) -> Outcome<(Vec<Request>, Vec<Reply>)> {
    let cases = rows::<OperatorCase>(input)?
        .into_iter()
        .map(|case| (case.id.clone(), case));
    let replies = by_id(
        rows::<OperatorReply>(output)?
            .into_iter()
            .map(|r| (r.id, r.operator)),
    )?;
    paired(cases, replies, |case, operator| {
        let [left, right] = case.choices.each_ref().map(String::as_str);
        if !matches!((left, right), ("+", "-") | ("==", "!=")) || !case.choices.contains(&operator)
        {
            return Err(format!(
                "unexpected operator pair or selected operator on {}",
                case.id
            )
            .into());
        }
        Ok((
            json!({"kind":"rust_operator_case", "prefix":case.prefix, "suffix":case.suffix, "choices":case.choices}),
            json!({"kind":"rust_operator_prediction", "operator":operator}),
        ))
    })
}

fn rust_pool(input: &str, output: &str, arm: &str) -> Outcome<(Vec<Request>, Vec<Reply>)> {
    let cases = rows::<RepairRequest>(input)?
        .into_iter()
        .map(|r| (r.id, r.case));
    let replies = by_id(
        rows::<PoolReply>(output)?
            .into_iter()
            .filter(|reply| reply.arm == arm)
            .map(|reply| (reply.id, reply.pool)),
    )?;
    paired(cases, replies, |case, pool| {
        let width = case.choices.len();
        let unique = pool.iter().collect::<BTreeSet<_>>();
        if width == 0
            || pool.is_empty()
            || unique.len() != pool.len()
            || pool
                .iter()
                .any(|bits| bits.len() != width || !bits.bytes().all(|b| matches!(b, b'0' | b'1')))
        {
            return Err("invalid ranked Rust pool for request width".into());
        }
        Ok((
            json!({"kind":"rust_repair_case", "template":case.template, "choices":case.choices,
                   "public_examples":case.public_examples, "ast":case.ast}),
            json!({"kind":"rust_repair_pool", "pool":pool}),
        ))
    })
}

fn take<T>(items: &mut impl Iterator<Item = T>) -> Outcome<T> {
    items.next().ok_or_else(|| "truncated graph fixture".into())
}

fn graph(input: &str, output: &str) -> Outcome<(Vec<Request>, Vec<Reply>)> {
    let source = fs::read_to_string(input)?;
    let mut tokens = source.split_ascii_whitespace();
    let mut next_int = || -> Outcome<usize> { Ok(take(&mut tokens)?.parse()?) };
    let vertices = next_int()?;
    let edge_count = next_int()?;
    let set_count = next_int()?;
    let endpoint_count = next_int()?;
    if vertices == 0 {
        return Err("graph requires at least one vertex".into());
    }
    let mut vertex = || -> Outcome<usize> {
        let value = next_int()?;
        if value >= vertices {
            return Err("vertex ID outside the graph".into());
        }
        Ok(value)
    };
    let edges = (0..edge_count)
        .map(|_| Ok([vertex()?, vertex()?]))
        .collect::<Outcome<Vec<_>>>()?;
    let set_queries = (0..set_count)
        .map(|_| vertex())
        .collect::<Outcome<Vec<_>>>()?;
    let endpoint_queries = (0..endpoint_count)
        .map(|_| Ok([vertex()?, vertex()?]))
        .collect::<Outcome<Vec<_>>>()?;
    let result = fs::read_to_string(output)?;
    let mut lines = result.lines();
    let mut reachable_sets = Vec::new();
    for start in &set_queries {
        let ordered = take(&mut lines)?
            .split(',')
            .map(str::parse)
            .collect::<Result<Vec<usize>, _>>()?;
        if ordered.windows(2).any(|pair| pair[0] >= pair[1])
            || ordered.iter().any(|&v| v >= vertices)
            || ordered.binary_search(start).is_err()
        {
            return Err("invalid ascending reachable set or missing reflexive vertex".into());
        }
        reachable_sets.push(ordered);
    }
    let reachable_endpoints = (0..endpoint_count)
        .map(|_| Ok(take(&mut lines)?.parse::<bool>()?))
        .collect::<Outcome<Vec<_>>>()?;
    if tokens.next().is_some() || lines.next().is_some() {
        return Err("graph input or output has trailing records".into());
    }
    let id = "graph-reachability-public-development-01".to_owned();
    Ok((
        vec![Request {
            id: id.clone(),
            case: json!({"kind":"directed_graph_reachability", "vertices":vertices,
        "edges":edges, "set_queries":set_queries, "endpoint_queries":endpoint_queries}),
        }],
        vec![Reply {
            id,
            prediction: json!({"kind":"graph_reachability_result", "reachable_sets":reachable_sets,
                                       "reachable_endpoints":reachable_endpoints}),
        }],
    ))
}

fn main() -> Outcome<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let (records, dir) = match args.as_slice() {
        [mode, input, output, dir] if mode == "graph" => (graph(input, output)?, dir),
        [mode, input, output, dir] if mode == "rust-operator" => (operators(input, output)?, dir),
        [mode, input, output, arm, dir] if mode == "rust-pool" => (rust_pool(input, output, arm)?, dir),
        _ => return Err("usage: violet-legacy-modules (graph|rust-operator) INPUT OUTPUT NEW_DIR | rust-pool INPUT OUTPUT ARM NEW_DIR".into()),
    };
    let dir = Path::new(dir);
    fs::create_dir(dir)?;
    write_rows(&dir.join("requests.jsonl"), &records.0)?;
    write_rows(&dir.join("predictions.jsonl"), &records.1)?;
    Ok(())
}
