use crate::fsm::{AgentEffect, AgentFsm, AgentInput, AgentState};
use crate::sandbox::{SandboxError, run_in_sandbox};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum HarnessError {
    #[error("sandbox error: {0}")]
    Sandbox(#[from] SandboxError),

    #[error("HTTP error contacting node-ctrl broker: {0}")]
    Http(#[from] reqwest::Error),
}

#[derive(Clone)]
pub struct HarnessConfig {
    pub ctrl_endpoint: String,
    pub lease_token: String,
    pub work_dir: PathBuf,
    pub trampoline_bin: Option<PathBuf>,
    pub max_steps: u32,
    pub token_budget: u64,
}

impl HarnessConfig {
    pub fn new(
        ctrl_endpoint: impl Into<String>,
        lease_token: impl Into<String>,
        work_dir: PathBuf,
    ) -> Self {
        Self {
            ctrl_endpoint: ctrl_endpoint.into().trim_end_matches('/').to_owned(),
            lease_token: lease_token.into(),
            work_dir,
            trampoline_bin: None,
            max_steps: 8,
            token_budget: 1024,
        }
    }
}

#[derive(Serialize)]
struct BrokerReq<'a> {
    prompt: &'a str,
    max_tokens: u64,
}

#[derive(Deserialize)]
struct BrokerResp {
    completion: String,
}

/// Executes an autonomous task using upstream `metron-sandbox` (Landlock + seccomp + memfd)
/// isolation + `node-ctrl` lease proxy.
pub async fn execute_task(
    cfg: &HarnessConfig,
    goal: String,
    tool_cmd: Vec<String>,
) -> Result<AgentFsm, HarnessError> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let mut fsm = AgentFsm::new(cfg.max_steps, cfg.token_budget);
    let mut effect = fsm.transition(AgentInput::StartTask { goal, tool_cmd });

    while !fsm.is_terminal() {
        match effect {
            AgentEffect::None => break,
            AgentEffect::RunSandboxTool { argv } => {
                let out =
                    run_in_sandbox(&cfg.work_dir, &argv, cfg.trampoline_bin.as_deref()).await?;
                effect = fsm.transition(AgentInput::ToolFinished {
                    exit_code: out.exit_code,
                    stdout: out.stdout,
                    stderr: out.stderr,
                });
            }
            AgentEffect::CallBrokeredLlm { prompt, max_tokens } => {
                let url = format!("{}/v1/llm/complete", cfg.ctrl_endpoint);
                let resp = client
                    .post(&url)
                    .bearer_auth(&cfg.lease_token)
                    .json(&BrokerReq {
                        prompt: &prompt,
                        max_tokens,
                    })
                    .send()
                    .await?;
                let status = resp.status().as_u16();
                if resp.status().is_success() {
                    let parsed: BrokerResp = resp.json().await?;
                    effect = fsm.transition(AgentInput::LlmResponded {
                        completion: parsed.completion,
                        tokens_used: max_tokens,
                    });
                } else {
                    let reason = resp.text().await.unwrap_or_default();
                    effect = fsm.transition(AgentInput::LlmRejected { status, reason });
                }
            }
        }
    }

    let _ = matches!(fsm.state, AgentState::Completed { .. });
    Ok(fsm)
}
