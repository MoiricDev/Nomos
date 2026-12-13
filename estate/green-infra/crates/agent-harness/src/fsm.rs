use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentState {
    Idle,
    Planning,
    RunningTool { command: String },
    CallingLlm { prompt: String },
    Completed { summary: String },
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentInput {
    StartTask {
        goal: String,
        tool_cmd: Vec<String>,
    },
    ToolFinished {
        exit_code: i32,
        stdout: String,
        stderr: String,
    },
    LlmResponded {
        completion: String,
        tokens_used: u64,
    },
    LlmRejected {
        status: u16,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentEffect {
    None,
    RunSandboxTool { argv: Vec<String> },
    CallBrokeredLlm { prompt: String, max_tokens: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrajectoryEvent {
    pub step: u32,
    pub state_tag: String,
    pub detail: String,
}

/// Pure Sans-I/O autonomous agent FSM with deterministic step cap & trajectory log.
#[derive(Debug, Clone)]
pub struct AgentFsm {
    pub state: AgentState,
    pub step: u32,
    pub max_steps: u32,
    pub token_budget: u64,
    pub tokens_spent: u64,
    pub goal: String,
    pub trajectory: Vec<TrajectoryEvent>,
}

impl AgentFsm {
    pub fn new(max_steps: u32, token_budget: u64) -> Self {
        Self {
            state: AgentState::Idle,
            step: 0,
            max_steps: max_steps.max(1),
            token_budget,
            tokens_spent: 0,
            goal: String::new(),
            trajectory: Vec::new(),
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self.state,
            AgentState::Completed { .. } | AgentState::Failed { .. }
        )
    }

    pub fn transition(&mut self, input: AgentInput) -> AgentEffect {
        if self.is_terminal() {
            return AgentEffect::None;
        }
        if self.step >= self.max_steps {
            self.fail("step limit exceeded");
            return AgentEffect::None;
        }
        self.step += 1;

        match input {
            AgentInput::StartTask { goal, tool_cmd } => {
                self.goal = goal;
                let cmd_label = tool_cmd.join(" ");
                self.state = AgentState::RunningTool {
                    command: cmd_label.clone(),
                };
                self.record("RunningTool", format!("exec sandbox: {cmd_label}"));
                AgentEffect::RunSandboxTool { argv: tool_cmd }
            }
            AgentInput::ToolFinished {
                exit_code,
                stdout,
                stderr,
            } => {
                if exit_code != 0 {
                    self.fail(&format!(
                        "sandbox tool failed (exit {exit_code}): {}",
                        stderr.trim()
                    ));
                    return AgentEffect::None;
                }
                let prompt = format!("Goal: {}\nSandbox output:\n{}", self.goal, stdout.trim());
                let remaining = self.token_budget.saturating_sub(self.tokens_spent);
                if remaining == 0 {
                    self.fail("local token budget exhausted");
                    return AgentEffect::None;
                }
                let req_tokens = remaining.min(256);
                self.state = AgentState::CallingLlm {
                    prompt: prompt.clone(),
                };
                self.record(
                    "CallingLlm",
                    format!("requesting <= {req_tokens} tokens via node-ctrl"),
                );
                AgentEffect::CallBrokeredLlm {
                    prompt,
                    max_tokens: req_tokens,
                }
            }
            AgentInput::LlmResponded {
                completion,
                tokens_used,
            } => {
                self.tokens_spent = self.tokens_spent.saturating_add(tokens_used);
                self.state = AgentState::Completed {
                    summary: completion.clone(),
                };
                self.record("Completed", completion);
                AgentEffect::None
            }
            AgentInput::LlmRejected { status, reason } => {
                self.fail(&format!("LLM broker rejected (HTTP {status}): {reason}"));
                AgentEffect::None
            }
        }
    }

    fn fail(&mut self, reason: &str) {
        self.state = AgentState::Failed {
            reason: reason.to_owned(),
        };
        self.record("Failed", reason.to_owned());
    }

    fn record(&mut self, tag: &str, detail: String) {
        self.trajectory.push(TrajectoryEvent {
            step: self.step,
            state_tag: tag.to_owned(),
            detail,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fsm_executes_deterministic_tool_then_brokered_llm_cycle() {
        let mut fsm = AgentFsm::new(4, 512);
        let e1 = fsm.transition(AgentInput::StartTask {
            goal: "inspect workdir".into(),
            tool_cmd: vec!["/bin/echo".into(), "hello".into()],
        });
        assert!(matches!(e1, AgentEffect::RunSandboxTool { .. }));

        let e2 = fsm.transition(AgentInput::ToolFinished {
            exit_code: 0,
            stdout: "hello\n".into(),
            stderr: String::new(),
        });
        assert!(matches!(
            e2,
            AgentEffect::CallBrokeredLlm {
                max_tokens: 256,
                ..
            }
        ));

        let e3 = fsm.transition(AgentInput::LlmResponded {
            completion: "verified".into(),
            tokens_used: 40,
        });
        assert_eq!(e3, AgentEffect::None);
        assert!(matches!(fsm.state, AgentState::Completed { .. }));
        assert_eq!(fsm.trajectory.len(), 3);
    }
}
