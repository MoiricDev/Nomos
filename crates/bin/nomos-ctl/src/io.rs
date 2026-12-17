//! Universal composable CLI stream I/O, formatting, and exit-code grammar (ADR 0040).

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use serde_json::Value;

use crate::CliError;

/// Maximum JSON payload size accepted from `stdin` or `--input <path>` (`16 MiB`).
pub const MAX_JSON_INPUT_BYTES: usize = 16 * 1024 * 1024;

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

/// Reads a JSON object from `stdin` (`"-"`) or a filesystem path, bounded to
/// [`MAX_JSON_INPUT_BYTES`] so oversized files and pipes fail closed without OOM.
///
/// Complexity: $O(B)$ time and auxiliary space in input byte length $B \le \text{MAX\_JSON\_INPUT\_BYTES}$.
pub fn read_input_json(source: &str) -> Result<Value, CliError> {
    let raw = match source {
        "-" => read_bounded_string(io::stdin().lock(), MAX_JSON_INPUT_BYTES, "stdin")?,
        path => read_bounded_file(Path::new(path), MAX_JSON_INPUT_BYTES, path)?,
    };
    let value: Value = serde_json::from_str(&raw)
        .map_err(|err| CliError::Usage(format!("invalid JSON input `{source}`: {err}")))?;
    reject_duplicate_json_keys(&raw, source)?;
    Ok(value)
}

fn read_bounded_file(path: &Path, max_bytes: usize, label: &str) -> Result<String, CliError> {
    let pre_meta = fs::symlink_metadata(path)
        .map_err(|err| CliError::Io(format!("failed inspecting input `{label}`: {err}")))?;
    if !pre_meta.file_type().is_file() {
        return Err(CliError::Io(format!(
            "refusing non-regular input `{label}` (FIFO, socket, symlink, or directory rejected)"
        )));
    }
    if pre_meta.len() > max_bytes as u64 {
        return Err(CliError::Usage(format!(
            "JSON input `{label}` exceeds {max_bytes} byte limit (size={})",
            pre_meta.len()
        )));
    }
    let file = File::open(path)
        .map_err(|err| CliError::Io(format!("failed reading input `{label}`: {err}")))?;
    read_bounded_string(file, max_bytes, label)
}

fn read_bounded_string<R: Read>(
    mut reader: R,
    max_bytes: usize,
    label: &str,
) -> Result<String, CliError> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut chunk)
            .map_err(|err| CliError::Io(format!("failed reading `{label}`: {err}")))?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > max_bytes {
            return Err(CliError::Usage(format!(
                "JSON input `{label}` exceeds {max_bytes} byte limit"
            )));
        }
        out.extend_from_slice(&chunk[..n]);
    }
    String::from_utf8(out)
        .map_err(|err| CliError::Usage(format!("invalid UTF-8 in JSON input `{label}`: {err}")))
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
            if token.starts_with('-')
                && (token.parse::<f64>().is_ok_and(|n| n == 0.0)
                    || token.parse::<f32>().is_ok_and(|n| n == 0.0))
            {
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
        assert!(reject_duplicate_json_keys(r#"{"a":-1e-30}"#, "-").is_ok());
        assert!(reject_duplicate_json_keys(r#"{"a":-1e-60}"#, "-").is_err());
        assert!(reject_duplicate_json_keys(r#"{"a":-1e-400}"#, "-").is_err());
        assert!(reject_duplicate_json_keys(r#"{"a":-0}"#, "-").is_err());
    }

    #[test]
    fn bounded_json_readers_enforce_exact_byte_ceiling() {
        let exact = b"{\"ok\":true}";
        assert_eq!(
            read_bounded_string(io::Cursor::new(exact), exact.len(), "mem").expect("exact"),
            "{\"ok\":true}"
        );
        let over = read_bounded_string(io::Cursor::new(exact), exact.len() - 1, "mem")
            .expect_err("over limit");
        assert!(matches!(over, CliError::Usage(_)));
        let bad_utf8 =
            read_bounded_string(io::Cursor::new([0xffu8]), 16, "mem").expect_err("invalid utf8");
        assert!(matches!(bad_utf8, CliError::Usage(_)));

        let tmp = std::env::temp_dir().join(format!(
            "nomos-ctl-bounded-file-{}.json",
            std::process::id()
        ));
        fs::write(&tmp, exact).expect("write exact");
        assert_eq!(
            read_bounded_file(&tmp, exact.len(), "tmp").expect("exact file"),
            "{\"ok\":true}"
        );
        let over_file =
            read_bounded_file(&tmp, exact.len() - 1, "tmp").expect_err("over file limit");
        assert!(over_file.to_string().contains("size="));
        let _ = fs::remove_file(&tmp);
    }
}
