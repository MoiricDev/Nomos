//! Universal composable CLI stream I/O, formatting, and exit-code grammar (ADR 0040).

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read, Write};

use serde_json::Value;

use crate::CliError;

/// Output serialization mode for composable `nomos-ctl` commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    /// Selects `json` when `stdout` is piped (non-TTY) and `text` on an interactive terminal.
    #[default]
    Auto,
    /// Single JSON object on `stdout` or `--output`.
    Json,
    /// Newline-delimited JSON objects (one per array entry for list commands).
    Ndjson,
    /// Human-readable plain text summary.
    Text,
}

/// Shared stream options (`--input`, `--output`, `--format`) across composable subcommands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IoOptions {
    /// Input JSON source (`"-"` for `stdin`, or a filesystem path).
    pub input: Option<String>,
    /// Output destination (`None` or `Some("-")` for `stdout`, else a filesystem path).
    pub output: Option<String>,
    /// Requested output format.
    pub format: OutputFormat,
}

/// Complete command execution result including deterministic exit code and stream options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionOutcome {
    /// Structured JSON payload produced by the command.
    pub value: Value,
    /// Deterministic exit code (`0` ok, `3` domain gate/proof rejection).
    pub exit_code: u8,
    /// Optional output destination path (`None` or `Some("-")` writes to `stdout`).
    pub output: Option<String>,
    /// Output serialization format.
    pub format: OutputFormat,
}

/// Parses `--format <json|ndjson|text>`.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn parse_format(raw: &str) -> Result<OutputFormat, CliError> {
    match raw {
        "json" => Ok(OutputFormat::Json),
        "ndjson" => Ok(OutputFormat::Ndjson),
        "text" => Ok(OutputFormat::Text),
        other => Err(CliError::Usage(format!(
            "invalid --format `{other}` (expected json|ndjson|text)"
        ))),
    }
}

/// Reads a JSON object from `stdin` (`"-"`) or a filesystem path.
///
/// Complexity: $O(B)$ time and auxiliary space in input byte length $B$.
pub fn read_input_json(source: &str) -> Result<Value, CliError> {
    let raw = match source {
        "-" => {
            let mut buf = String::new();
            io::stdin()
                .read_to_string(&mut buf)
                .map_err(|err| CliError::Io(format!("failed reading stdin: {err}")))?;
            buf
        }
        path => fs::read_to_string(path)
            .map_err(|err| CliError::Io(format!("failed reading input `{path}`: {err}")))?,
    };
    let value: Value = serde_json::from_str(&raw)
        .map_err(|err| CliError::Usage(format!("invalid JSON input `{source}`: {err}")))?;
    reject_duplicate_json_keys(&raw, source)?;
    Ok(value)
}

fn reject_duplicate_json_keys(raw: &str, source: &str) -> Result<(), CliError> {
    let bytes = raw.as_bytes();
    let mut pos = 0usize;
    check_json_value(raw, bytes, &mut pos, source)
}

fn skip_json_ws(bytes: &[u8], pos: &mut usize) {
    while let Some(&b) = bytes.get(*pos) {
        match b {
            b' ' | b'\t' | b'\r' | b'\n' => *pos += 1,
            _ => break,
        }
    }
}

fn scan_json_string(
    raw: &str,
    bytes: &[u8],
    pos: &mut usize,
    source: &str,
) -> Result<String, CliError> {
    let start = *pos;
    *pos += 1; // opening quote
    while let Some(&b) = bytes.get(*pos) {
        match b {
            b'\\' => *pos += 2,
            b'"' => {
                *pos += 1;
                return serde_json::from_str(&raw[start..*pos]).map_err(|err| {
                    CliError::Usage(format!("invalid JSON string in `{source}`: {err}"))
                });
            }
            _ => *pos += 1,
        }
    }
    Err(CliError::Usage(format!(
        "unterminated JSON string in `{source}`"
    )))
}

fn check_json_value(
    raw: &str,
    bytes: &[u8],
    pos: &mut usize,
    source: &str,
) -> Result<(), CliError> {
    skip_json_ws(bytes, pos);
    match bytes.get(*pos) {
        Some(b'{') => {
            *pos += 1;
            skip_json_ws(bytes, pos);
            if matches!(bytes.get(*pos), Some(b'}')) {
                *pos += 1;
                return Ok(());
            }
            let mut seen = BTreeSet::new();
            loop {
                skip_json_ws(bytes, pos);
                let key = scan_json_string(raw, bytes, pos, source)?;
                if !seen.insert(key.clone()) {
                    return Err(CliError::Usage(format!(
                        "duplicate JSON key `{key}` in `{source}`"
                    )));
                }
                skip_json_ws(bytes, pos);
                *pos += 1; // ':'
                check_json_value(raw, bytes, pos, source)?;
                skip_json_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(b',') => *pos += 1,
                    Some(b'}') => {
                        *pos += 1;
                        return Ok(());
                    }
                    _ => return Ok(()),
                }
            }
        }
        Some(b'[') => {
            *pos += 1;
            skip_json_ws(bytes, pos);
            if matches!(bytes.get(*pos), Some(b']')) {
                *pos += 1;
                return Ok(());
            }
            loop {
                check_json_value(raw, bytes, pos, source)?;
                skip_json_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(b',') => *pos += 1,
                    Some(b']') => {
                        *pos += 1;
                        return Ok(());
                    }
                    _ => return Ok(()),
                }
            }
        }
        Some(b'"') => {
            let _ = scan_json_string(raw, bytes, pos, source)?;
            Ok(())
        }
        Some(_) => {
            let start = *pos;
            while let Some(&b) = bytes.get(*pos) {
                match b {
                    b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b']' => break,
                    _ => *pos += 1,
                }
            }
            let token = &raw[start..*pos];
            if token.starts_with('-') && token.parse::<f64>().is_ok_and(|n| n == 0.0) {
                return Err(CliError::Usage(format!(
                    "negative zero JSON number `{token}` in `{source}`"
                )));
            }
            Ok(())
        }
        None => Ok(()),
    }
}

/// Renders `value` according to `format` (resolving [`OutputFormat::Auto`] via `is_tty`).
///
/// Complexity: $O(S)$ time and auxiliary space in serialized JSON byte size $S$.
pub fn render_output(value: &Value, format: OutputFormat, is_tty: bool) -> String {
    let resolved = match format {
        OutputFormat::Auto if is_tty => OutputFormat::Text,
        OutputFormat::Auto => OutputFormat::Json,
        other => other,
    };
    match resolved {
        OutputFormat::Json | OutputFormat::Auto => value.to_string(),
        OutputFormat::Ndjson => {
            if let Some(items) = value.get("capabilities").and_then(Value::as_array) {
                items
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                value.to_string()
            }
        }
        OutputFormat::Text => render_text(value),
    }
}

fn render_text(value: &Value) -> String {
    if let Some(items) = value.get("capabilities").and_then(Value::as_array) {
        let mut lines = Vec::with_capacity(items.len());
        for entry in items {
            let id = entry["id"].as_str().unwrap_or("-");
            let owner = entry["owner"].as_str().unwrap_or("-");
            let api = entry["api_surface"].as_str().unwrap_or("-");
            let cli = entry["cli_command"].as_str().unwrap_or("-");
            lines.push(format!("{id}\t{owner}\t{api}\t{cli}"));
        }
        return lines.join("\n");
    }
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// Writes `rendered` (with trailing newline) to `stdout` or the requested file path.
///
/// Complexity: $O(S)$ time in rendered byte length $S$, $O(1)$ auxiliary space.
pub fn write_output(rendered: &str, output: Option<&str>) -> Result<(), CliError> {
    match output {
        None | Some("-") => {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "{rendered}")
                .map_err(|err| CliError::Io(format!("failed writing stdout: {err}")))
        }
        Some(path) => fs::write(path, format!("{rendered}\n"))
            .map_err(|err| CliError::Io(format!("failed writing output `{path}`: {err}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn format_parsing_and_rendering_handle_all_modes() {
        assert_eq!(parse_format("json").unwrap(), OutputFormat::Json);
        assert_eq!(parse_format("ndjson").unwrap(), OutputFormat::Ndjson);
        assert_eq!(parse_format("text").unwrap(), OutputFormat::Text);
        assert!(parse_format("yaml").is_err());

        let obj = json!({"k": 1});
        assert_eq!(render_output(&obj, OutputFormat::Auto, false), "{\"k\":1}");
        assert!(render_output(&obj, OutputFormat::Auto, true).contains("\"k\": 1"));
        assert_eq!(
            render_output(&obj, OutputFormat::Ndjson, false),
            "{\"k\":1}"
        );
    }

    #[test]
    fn duplicate_json_key_scanner_rejects_escaped_nested_and_array_duplicates() {
        assert!(reject_duplicate_json_keys(r#"{}"#, "-").is_ok());
        assert!(reject_duplicate_json_keys(r#"[]"#, "-").is_ok());
        assert!(reject_duplicate_json_keys(r#"{"a":"x\"y","b":[1,true,null,{}]}"#, "-").is_ok());
        assert!(reject_duplicate_json_keys(r#"{"a":1,"a":2}"#, "-").is_err());
        assert!(reject_duplicate_json_keys(r#"{"\u0061":1,"a":2}"#, "-").is_err());
        assert!(reject_duplicate_json_keys(r#"{"o":{"k":1,"k":2}}"#, "-").is_err());
        assert!(reject_duplicate_json_keys(r#"[{"k":1,"k":2}]"#, "-").is_err());
    }
}
