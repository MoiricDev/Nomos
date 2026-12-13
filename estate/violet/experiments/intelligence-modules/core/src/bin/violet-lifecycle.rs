//! Streaming command boundary for the experiment host.
use std::io::{self, BufRead, Write};

use serde::Deserialize;
use serde_json::{Value, json};
use violet_modules::lifecycle::{Event, Lifecycle};

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Apply { event: Event },
    Snapshot,
}

fn handle(core: &mut Lifecycle, line: &str) -> Result<Value, String> {
    match serde_json::from_str(line).map_err(|error| error.to_string())? {
        Command::Apply { event } => core
            .apply(event)
            .map(|result| json!({ "admission": result })),
        Command::Snapshot => Ok(json!({ "snapshot": core.snapshot() })),
    }
}

fn main() -> io::Result<()> {
    let mut core = Lifecycle::default();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let reply = handle(&mut core, &line?).unwrap_or_else(|error| json!({ "error": error }));
        writeln!(stdout, "{reply}")?;
        stdout.flush()?;
    }
    Ok(())
}
