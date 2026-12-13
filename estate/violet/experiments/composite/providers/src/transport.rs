use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::symlink;
use std::process::{Command, Stdio};

use crate::{Error, ProviderResult};

pub const FROZEN_CLI_VERSION: &str = "0.167.1";
const LOCALE: &str = "C.UTF-8";
const MAX_TRACE: usize = 512 * 1024;
const DISABLED_FEATURES: &[&str] = &[
    "apps",
    "browser_use",
    "browser_use_external",
    "code_mode",
    "computer_use",
    "goals",
    "hooks",
    "image_generation",
    "incremental_tools",
    "memories",
    "multi_agent",
    "multi_agent_v2",
    "plugin_discovery_prefetch",
    "plugins",
    "shell_snapshot",
    "shell_tool",
    "sleep_tool",
    "standalone_web_search",
    "tool_suggest",
    "unbounded_connection_retries",
    "unified_exec",
    "view_image",
    "workspace_dependencies",
    "fast_mode",
    "ultrafast_mode",
];

fn launch_arguments(model: &str, effort: &str, schema_path: &str) -> Vec<String> {
    let mut args: Vec<_> = [
        "--kill-after=5s",
        "300s",
        "codex",
        "exec",
        "--ignore-user-config",
        "--ignore-rules",
        "--ephemeral",
        "--json",
        "--strict-config",
        "--skip-git-repo-check",
        "--color",
        "never",
        "--sandbox",
        "read-only",
        "-m",
        model,
        "-c",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    args.push(format!("model_reasoning_effort={effort:?}"));
    args.extend(["-c", "model_provider=\"openai\"", "-c", "approval_policy=\"never\"",
        "-c", "web_search=\"disabled\"", "-c", "project_doc_max_bytes=0", "-c",
        "developer_instructions=\"Respond directly in the requested JSON schema. Do not call any tool.\"",
        "--output-schema", schema_path].into_iter().map(str::to_owned));
    for feature in DISABLED_FEATURES {
        args.extend(["--disable".to_owned(), (*feature).to_owned()]);
    }
    args.push("-".to_owned());
    args
}

pub fn isolation_contract(model: &str, effort: &str) -> Value {
    json!({"program": "timeout", "argv": launch_arguments(model, effort, "{ephemeral_schema_path}"),
        "codex_cli_version": FROZEN_CLI_VERSION, "isolated_empty_cwd": true,
        "environment": {"inherited": ["PATH"], "HOME": "isolated", "CODEX_HOME": "isolated", "LANG": LOCALE},
        "auth": "existing_chatgpt_login_via_cli", "trace": "one_turn_no_observed_tools_retries_or_extras"})
}

pub fn check_frozen_cli_version() -> ProviderResult<()> {
    let status = Command::new("codex")
        .arg("--version")
        .output()
        .map_err(|_| Error("codex_version_unavailable"))?;
    if !status.status.success()
        || std::str::from_utf8(&status.stdout).ok().map(str::trim)
            != Some(&format!("codex-cli {FROZEN_CLI_VERSION}"))
    {
        return Err(Error("codex_frozen_version_mismatch"));
    }
    Ok(())
}

pub struct Response {
    pub result: Value,
    pub id: String,
    pub usage: Value,
}

#[derive(Default)]
pub struct Observation {
    pub id: Option<String>,
    pub usage: Option<Value>,
}

pub struct Prepared {
    _directory: tempfile::TempDir,
    command: Command,
}

impl Prepared {
    pub fn new(schema: &Value, model: &str, effort: &str) -> ProviderResult<Self> {
        let source = std::env::var_os("CODEX_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::home_dir().map(|path| path.join(".codex")))
            .ok_or(Error("auth_home_missing"))?;
        let root = tempfile::Builder::new()
            .prefix("violet-codex-")
            .tempdir_in("/tmp")
            .map_err(|_| Error("isolation_directory_failed"))?;
        let home = root.path().join("home");
        let codex_home = root.path().join("codex");
        let cwd = root.path().join("empty");
        for directory in [&home, &codex_home, &cwd] {
            std::fs::create_dir(directory).map_err(|_| Error("isolation_directory_failed"))?;
        }
        // The installed CLI reads its normal login through this link. The adapter never reads credentials.
        let auth = source.join("auth.json");
        if !auth.is_file() {
            return Err(Error("codex_login_unavailable"));
        }
        symlink(auth, codex_home.join("auth.json"))
            .map_err(|_| Error("codex_login_unavailable"))?;
        let schema_file = root.path().join("schema.json");
        std::fs::write(&schema_file, schema.to_string())
            .map_err(|_| Error("schema_write_failed"))?;
        let mut command = Command::new("timeout");
        command
            .env_clear()
            .env(
                "PATH",
                std::env::var_os("PATH").ok_or(Error("path_missing"))?,
            )
            .env("HOME", &home)
            .env("CODEX_HOME", &codex_home)
            .env("LANG", LOCALE)
            .current_dir(&cwd)
            .args(launch_arguments(
                model,
                effort,
                schema_file.to_str().ok_or(Error("schema_path_invalid"))?,
            ))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Ok(Self {
            _directory: root,
            command,
        })
    }

    pub fn call(self, prompt: &str) -> ProviderResult<Response> {
        self.call_observed(prompt, &mut Observation::default())
    }

    pub fn call_observed(
        mut self,
        prompt: &str,
        observed: &mut Observation,
    ) -> ProviderResult<Response> {
        let mut child = self
            .command
            .spawn()
            .map_err(|_| Error("codex_launch_failed"))?;
        if child
            .stdin
            .take()
            .ok_or(Error("codex_input_failed"))?
            .write_all(prompt.as_bytes())
            .is_err()
        {
            stop(&child);
            let _ = child.wait();
            return Err(Error("codex_input_failed"));
        }
        let stdout = child.stdout.take().ok_or(Error("codex_trace_missing"))?;
        let response = parse_trace(
            &mut BufReader::new(stdout.take(MAX_TRACE as u64 + 1)),
            observed,
        );
        if response.is_err() {
            stop(&child);
        }
        let status = child.wait().map_err(|_| Error("codex_wait_failed"))?;
        match (response, status.code()) {
            (Err(Error("codex_trace_incomplete")), Some(124)) => Err(Error("codex_timeout")),
            (Err(Error("codex_trace_incomplete")), Some(code)) if code != 0 => {
                Err(Error("codex_failed"))
            }
            (Ok(_), code) if code != Some(0) => Err(Error("codex_failed")),
            (response, _) => response,
        }
    }
}

fn stop(child: &std::process::Child) {
    // GNU timeout forwards TERM to the process group and retains its kill-after deadline.
    let _ = Command::new("/usr/bin/kill")
        .args(["--signal", "TERM", &child.id().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn parse_trace(stream: &mut impl BufRead, observed: &mut Observation) -> ProviderResult<Response> {
    let mut result = None;
    let mut turns = 0;
    let mut line = String::new();
    let mut bytes = 0;
    loop {
        line.clear();
        let count = stream
            .read_line(&mut line)
            .map_err(|_| Error("codex_trace_invalid"))?;
        if count == 0 {
            break;
        }
        bytes += count;
        if bytes > MAX_TRACE {
            return Err(Error("codex_trace_too_large"));
        }
        let event: Value = serde_json::from_str(&line).map_err(|_| Error("codex_trace_invalid"))?;
        match event["type"].as_str() {
            Some("thread.started") if observed.id.is_none() && turns == 0 => {
                observed.id = Some(
                    event["thread_id"]
                        .as_str()
                        .ok_or(Error("codex_thread_id_missing"))?
                        .to_string(),
                );
            }
            Some("turn.started") if observed.id.is_some() && turns == 0 => turns += 1,
            Some("item.started" | "item.updated" | "item.completed")
                if turns == 1 && observed.usage.is_none() =>
            {
                let item = &event["item"];
                match item["type"].as_str() {
                    Some("reasoning") => (),
                    Some("agent_message") if event["type"] != "item.completed" => (),
                    Some("agent_message") if result.is_none() => {
                        let text = item["text"]
                            .as_str()
                            .ok_or(Error("codex_message_missing"))?;
                        result = Some(
                            serde_json::from_str(text).map_err(|_| Error("result_invalid_json"))?,
                        );
                    }
                    _ => return Err(Error("codex_tool_or_extra_trace_item")),
                }
            }
            Some("turn.completed")
                if turns == 1 && result.is_some() && observed.usage.is_none() =>
            {
                let usage = &event["usage"];
                let count = |key: &str| usage[key].as_u64().ok_or(Error("codex_usage_missing"));
                let input = count("input_tokens")?;
                let output = count("output_tokens")?;
                observed.usage = Some(json!({"input_tokens": input, "output_tokens": output,
                    "total_tokens": input.checked_add(output).ok_or(Error("codex_usage_invalid"))?,
                    "cached_tokens": count("cached_input_tokens")?,
                    "reasoning_tokens": usage["reasoning_output_tokens"].as_u64()}));
            }
            Some("error" | "turn.failed") => return Err(Error("codex_failed_or_retried")),
            _ => return Err(Error("codex_unexpected_trace_event")),
        }
    }
    if turns != 1 {
        return Err(Error("codex_trace_incomplete"));
    }
    Ok(Response {
        result: result.ok_or(Error("codex_trace_incomplete"))?,
        id: observed.id.clone().ok_or(Error("codex_trace_incomplete"))?,
        usage: observed
            .usage
            .clone()
            .ok_or(Error("codex_trace_incomplete"))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = concat!(
        r#"{"type":"thread.started","thread_id":"synthetic"}"#,
        "\n",
        r#"{"type":"turn.started"}"#,
        "\n"
    );
    const MESSAGE: &str = concat!(
        r#"{"type":"item.completed","item":{"type":"agent_message","text":"{\"mask\":\"101\"}"}}"#,
        "\n"
    );
    const END: &str = concat!(
        r#"{"type":"turn.completed","usage":{"input_tokens":10,"cached_input_tokens":2,"output_tokens":5,"reasoning_output_tokens":1}}"#,
        "\n"
    );

    #[test]
    fn accepts_only_a_complete_tool_free_turn() {
        let trace = [START, MESSAGE, END].concat();
        let result = parse_trace(&mut trace.as_bytes(), &mut Observation::default()).unwrap();
        assert_eq!(result.id, "synthetic");
        assert_eq!(result.usage["total_tokens"], 15);
        assert_eq!(result.result["mask"], "101");
    }

    #[test]
    fn rejects_tools_retries_and_additional_turns() {
        let invalid = [
            (
                r#"{"type":"item.started","item":{"type":"command_execution"}}"#,
                "codex_tool_or_extra_trace_item",
            ),
            (
                r#"{"type":"item.started","item":{"type":"mcp_tool_call"}}"#,
                "codex_tool_or_extra_trace_item",
            ),
            (
                r#"{"type":"error","message":"Reconnecting"}"#,
                "codex_failed_or_retried",
            ),
            (r#"{"type":"turn.started"}"#, "codex_unexpected_trace_event"),
        ];
        for (event, code) in invalid {
            let trace = [START, event, "\n", MESSAGE, END].concat();
            let mut observed = Observation::default();
            assert_eq!(
                parse_trace(&mut trace.as_bytes(), &mut observed).err(),
                Some(Error(code))
            );
            assert_eq!(observed.id.as_deref(), Some("synthetic"));
            assert!(observed.usage.is_none());
        }
    }
}
