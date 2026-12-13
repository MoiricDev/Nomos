use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::error::Error;
use std::fs::{self, File};
use std::io::BufReader;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

const REQUEST_CAP: usize = 32 * 1024;
const STATE_RESERVE: usize = 4 * 1024;
const ENVELOPE_RESERVE: usize = 1024;
const PAGE_CAP: usize = REQUEST_CAP - STATE_RESERVE - ENVELOPE_RESERVE;

type Fallible<T> = Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Projection {
    question_id: String,
    question: String,
    haystack_dates: Vec<String>,
    haystack_sessions: Vec<Vec<Turn>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    role: Speaker,
    content: String,
}

#[derive(Copy, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Speaker {
    User,
    Assistant,
}

#[derive(Serialize)]
struct Event<'a> {
    session: usize,
    turn: usize,
    timestamp: &'a str,
    role: Speaker,
    source_id: String,
    content: &'a str,
}

impl Event<'_> {
    fn flat(&self) -> (usize, usize, &str, Speaker, &str, &str) {
        (
            self.session,
            self.turn,
            self.timestamp,
            self.role,
            &self.source_id,
            self.content,
        )
    }
}

#[derive(Serialize)]
struct RootSummary {
    root: String,
    ordered_records_sha256: String,
    turns: usize,
    pages: usize,
    max_page_bytes: usize,
}

fn private_dir(path: &Path) -> Fallible<()> {
    fs::DirBuilder::new().mode(0o700).create(path)?;
    Ok(())
}

fn write_json(path: &Path, payload: &[u8]) -> Fallible<()> {
    use std::io::Write;
    let mut output = File::create_new(path)?;
    output.write_all(payload)?;
    output.write_all(b"\n")?;
    Ok(())
}

fn flush_page(output: &Path, page_number: usize, events: &[Event<'_>]) -> Fallible<usize> {
    let flat = serde_json::to_vec(&events.iter().map(Event::flat).collect::<Vec<_>>())?;
    let structured = serde_json::to_vec(events)?;
    let size = 1 + flat.len().max(structured.len());
    if size > PAGE_CAP {
        return Err("page exceeds common request budget".into());
    }
    let name = format!("page-{page_number:03}.json");
    write_json(&output.join("flat").join(&name), &flat)?;
    write_json(&output.join("structured").join(&name), &structured)?;
    Ok(size)
}

fn paginate(root: &Projection, output: &Path, index: usize) -> Fallible<RootSummary> {
    if root.haystack_dates.len() != root.haystack_sessions.len()
        || root.haystack_dates.is_empty()
        || root.haystack_dates.windows(2).any(|pair| pair[0] > pair[1])
    {
        return Err("history must contain chronological, paired session dates".into());
    }
    let root_label = format!("root-{index:03}");
    let root_output = output.join(&root_label);
    private_dir(&root_output)?;
    private_dir(&root_output.join("flat"))?;
    private_dir(&root_output.join("structured"))?;

    let mut events = Vec::new();
    for (session, (date, turns)) in root
        .haystack_dates
        .iter()
        .zip(&root.haystack_sessions)
        .enumerate()
    {
        if date.is_empty() || turns.is_empty() {
            return Err("empty session or date in projection".into());
        }
        for (turn, record) in turns.iter().enumerate() {
            let source_address = serde_json::to_vec(&(&root.question_id, session, turn))?;
            events.push(Event {
                session,
                turn,
                timestamp: date,
                role: record.role,
                source_id: format!("{:x}", Sha256::digest(source_address)),
                content: &record.content,
            });
        }
    }

    let mut page = 0;
    let mut start = 0;
    let mut flat_bytes = 3;
    let mut object_bytes = 3;
    let mut max_page = 0;
    let mut canonical = Sha256::new();
    for (index, event) in events.iter().enumerate() {
        let flat = serde_json::to_vec(&event.flat())?;
        let object = serde_json::to_vec(event)?;
        canonical.update(&flat);
        canonical.update(b"\n");
        if flat.len().max(object.len()) + 3 > PAGE_CAP {
            return Err("single public turn exceeds the paired page allowance".into());
        }
        let separator = usize::from(start != index);
        if (flat_bytes + flat.len() + separator).max(object_bytes + object.len() + separator)
            > PAGE_CAP
        {
            max_page = max_page.max(flush_page(&root_output, page, &events[start..index])?);
            page += 1;
            start = index;
            flat_bytes = 3;
            object_bytes = 3;
        }
        let separator = usize::from(start != index);
        flat_bytes += flat.len() + separator;
        object_bytes += object.len() + separator;
    }
    max_page = max_page.max(flush_page(&root_output, page, &events[start..])?);
    let query = serde_json::to_vec(&serde_json::json!({"question": root.question}))?;
    if query.len() + 1 > PAGE_CAP {
        return Err("query cannot fit the common request allowance".into());
    }
    write_json(&root_output.join("query.json"), &query)?;
    Ok(RootSummary {
        root: root_label,
        ordered_records_sha256: format!("{:x}", canonical.finalize()),
        turns: events.len(),
        pages: page + 1,
        max_page_bytes: max_page,
    })
}

fn main() -> Fallible<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [projection, output] = args.as_slice() else {
        return Err("usage: violet-longmem-pager ANSWER_FREE_PROJECTION FRESH_OUTPUT".into());
    };
    let input: Vec<Projection> = serde_json::from_reader(BufReader::new(File::open(projection)?))?;
    let mut identifiers = HashSet::new();
    if input.is_empty()
        || input.iter().any(|root| {
            root.question.is_empty()
                || root.question_id.is_empty()
                || !identifiers.insert(&root.question_id)
        })
    {
        return Err("projection must contain nonempty questions and distinct root IDs".into());
    }
    private_dir(output)?;
    let roots = input
        .iter()
        .enumerate()
        .map(|(index, root)| paginate(root, output, index))
        .collect::<Fallible<Vec<_>>>()?;
    let manifest = serde_json::json!({
        "request_cap_bytes": REQUEST_CAP,
        "reserved_context_bytes": STATE_RESERVE,
        "reserved_envelope_bytes": ENVELOPE_RESERVE,
        "page_cap_bytes": PAGE_CAP,
        "ingestion_calls_per_arm": roots.iter().map(|root| root.pages).sum::<usize>(),
        "query_calls_per_arm": roots.len(),
        "roots": roots,
    });
    write_json(
        &output.join("admission.json"),
        &serde_json::to_vec(&manifest)?,
    )?;
    Ok(())
}
