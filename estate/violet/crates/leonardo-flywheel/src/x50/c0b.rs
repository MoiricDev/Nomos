use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use super::process::JsonProcess;
use super::types::{Arm, Manifest};
use crate::mistral_srv::MistralServer;
use crate::sys_metrics::{current_cgroup_dir, sha256_bytes};
use crate::x41_srv::{GenParams, complete_with_timeout};

const LOCK_TASK: &str = "two_rwlock_order_v1";

pub struct C0b {
    server: MistralServer,
    verifier: PathBuf,
    menu_binary: PathBuf,
    session: String,
    resets: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    kind: String,
    text: String,
    slot: u8,
}

fn draft_schema() -> Value {
    json!({
        "type":"object", "additionalProperties":false,
        "required":["kind","text","slot"],
        "properties":{
            "kind":{"type":"string","enum":["direct","clarify","verify"]},
            "text":{"type":"string"},
            "slot":{"type":"integer","minimum":0,"maximum":8}
        }
    })
}

impl C0b {
    pub fn start(manifest: &Manifest, log: &Path) -> Result<Self> {
        let cfg = &manifest.engines[&Arm::C0b];
        let server = MistralServer::start(
            &cfg.binary.path,
            cfg.tokenizer
                .path
                .parent()
                .context("missing C0b model directory")?,
            Some(&cfg.weights.path),
            None,
            None,
            manifest.c0b_context_tokens,
            &draft_schema(),
            log,
            current_cgroup_dir(),
        )?;
        Ok(Self {
            server,
            verifier: manifest.verifier.path.clone(),
            menu_binary: manifest.engines[&Arm::K32].binary.path.clone(),
            session: String::new(),
            resets: 0,
        })
    }

    pub fn reset(&mut self) {
        self.resets += 1;
        self.session = format!("x50-c0b-{}-{}", std::process::id(), self.resets);
    }

    pub fn turn(&mut self, request: &Value, deadline: Instant) -> Result<Value> {
        let user = request["user"].as_str().context("missing prompt")?;
        let system = request["system"]
            .as_str()
            .context("missing system prompt")?;
        let transcript = request["transcript"]
            .as_array()
            .context("missing transcript")?;
        let revision = request["revision"].as_u64().context("missing revision")?;
        let max_tokens: u32 = request["max_tokens"]
            .as_u64()
            .context("missing token cap")?
            .try_into()?;
        let seed = request["seed"].as_u64().context("missing seed")?;
        let formal = matches!(
            request["domain"].as_str(),
            Some("bitemporal" | "formal_constraint" | "state_machine")
        );
        let menus = self.proposals(user, deadline)?;
        let mut messages = vec![json!({"role":"system","content":system})];
        for turn in transcript {
            messages.push(json!({"role":"user","content":turn["user"]}));
            messages.push(json!({"role":"assistant","content":turn["assistant"]}));
        }
        let routing = if menus.is_empty() {
            "Use kind direct for a self-contained answer, or clarify for a question about a missing premise. Put your response in text and set slot to zero.".into()
        } else {
            format!(
                "Choose a verification candidate or ask for missing premises. For verification use kind verify, put its one-based position in slot, and leave text empty. For clarification use kind clarify, put your question in text, and set slot to zero. Candidates: {}",
                serde_json::to_string(&menus)?
            )
        };
        messages.push(json!({"role":"user","content":format!("{user}\n\n{routing}")}));
        let schema = draft_schema();
        let r = complete_with_timeout(
            &mut self.server,
            &messages,
            &GenParams {
                temperature: 0.0,
                top_p: None,
                seed,
                max_tokens,
                schema: Some(("x50_turn", &schema)),
                timeout_secs: 0,
            },
            deadline.saturating_duration_since(Instant::now()),
        );
        if let Some(error) = r.error {
            anyhow::bail!("C0b generation: {error}");
        }
        let tokens = r.completion_tokens.context("missing C0b token usage")?;
        let draft: Draft = serde_json::from_str(&r.raw_output).context("invalid C0b draft")?;
        let mut trace = json!({"tool_calls":0,"route":draft.kind});
        let reply = match draft.kind.as_str() {
            "direct" if !formal && menus.is_empty() && draft.slot == 0 => draft.text,
            "clarify" if draft.slot == 0 => draft.text,
            "verify"
                if draft.text.is_empty() && request["tool_calls"].as_u64().unwrap_or(0) > 0 =>
            {
                let index = usize::from(draft.slot)
                    .checked_sub(1)
                    .context("invalid candidate slot")?;
                let (reply, verified_trace) = self.verify(
                    revision,
                    &menus,
                    index,
                    request["tool_calls"].as_u64().unwrap_or(0),
                    deadline,
                )?;
                trace = verified_trace;
                reply
            }
            _ => "Please provide a formal domain or a supported task interface.".into(),
        };
        trace["proposals"] = json!(menus);
        ensure!(!reply.trim().is_empty(), "missing C0b output");
        Ok(json!({
            "type":"turn","revision":revision,"reply":reply,"trace":trace,
            "telemetry":{"completion_tokens":tokens}
        }))
    }

    fn proposals(&self, user: &str, deadline: Instant) -> Result<Vec<Value>> {
        let mut child = JsonProcess::start(&self.menu_binary, &["--proposal-menu".into()], true)?;
        let response = child.exchange(&json!({"user":user}), deadline)?;
        child.wait_success(deadline)?;
        let proposals = response["proposals"]
            .as_array()
            .context("missing proposal menu")?;
        ensure!(proposals.len() <= 8, "too many shared proposals");
        Ok(proposals.clone())
    }

    fn verify(
        &self,
        turn_revision: u64,
        menu: &[Value],
        index: usize,
        tool_budget: u64,
        deadline: Instant,
    ) -> Result<(String, Value)> {
        let proposal = menu
            .get(index)
            .context("selected candidate outside the menu")?;
        let receipt = self.receipt(turn_revision, proposal, deadline)?;
        let outcome = &receipt["outcome"];
        let repair = (tool_budget >= 2)
            .then(|| repair_candidate(menu, outcome))
            .flatten();
        if let Some(repair_index) = repair {
            let repair = &menu[repair_index];
            let repair_receipt = self.receipt(turn_revision, repair, deadline)?;
            let mut answer = format_verified(repair, &repair_receipt["outcome"])?;
            if outcome["witness"]["cycle"] == true {
                answer = format!("The opposing lock orders permit a deadlock cycle. {answer}");
            }
            return Ok((
                answer,
                json!({
                    "tool_calls":2,"route":"verify","proposal":repair,"receipt":repair_receipt,
                    "selected_index":repair_index,"initial_receipt":receipt,"initial_index":index
                }),
            ));
        }
        let answer = format_verified(proposal, outcome)?;
        Ok((
            answer,
            json!({
                "tool_calls":1,"route":"verify","proposal":proposal,"receipt":receipt,"selected_index":index
            }),
        ))
    }

    fn receipt(&self, turn_revision: u64, proposal: &Value, deadline: Instant) -> Result<Value> {
        ensure!(Instant::now() < deadline, "C0b verifier budget exhausted");
        let proposal_json = serde_json::to_string(proposal)?;
        let proposal_digest = sha256_bytes(proposal_json.as_bytes());
        let request = json!({"session_id":self.session,"turn_revision":turn_revision,
            "proposal_digest":proposal_digest,"proposal_json":proposal_json});
        let mut child = JsonProcess::start(&self.verifier, &["verify-turn".into()], true)?;
        let receipt = child.exchange(&request, deadline)?;
        child.wait_success(deadline)?;
        ensure!(
            receipt["session_id"] == request["session_id"]
                && receipt["turn_revision"] == request["turn_revision"]
                && receipt["proposal_digest"] == request["proposal_digest"]
                && receipt["outcome"]["kind"] == proposal["kind"],
            "C0b verifier receipt does not bind to proposal and turn"
        );
        Ok(receipt)
    }
}

fn repair_candidate(menu: &[Value], outcome: &Value) -> Option<usize> {
    let required = outcome["witness"]["required"].as_array()?;
    if outcome["kind"] != "rust"
        || outcome["task"] != LOCK_TASK
        || outcome["passed"] != false
        || required.len() != 2
    {
        return None;
    }
    menu.iter().position(|proposal| {
        proposal["kind"] == "rust"
            && proposal["task"] == LOCK_TASK
            && proposal["assign_session"].as_array() == Some(required)
            && proposal["evict_expired"].as_array() == Some(required)
    })
}

fn format_verified(proposal: &Value, outcome: &Value) -> Result<String> {
    match proposal["kind"].as_str() {
        Some("h46a") => {
            let scope = if outcome["equivalent_to_spec"] == true {
                "the grounded specification"
            } else {
                "the submitted constraints"
            };
            let mut reply = match outcome["verdict"].as_str() {
                Some("sat") => format!("Metron found {scope} satisfiable."),
                Some("unsat" | "contradiction") => format!("Metron found {scope} unsatisfiable."),
                _ => anyhow::bail!("invalid H46a verdict"),
            };
            if let Some(core) = outcome["conflict_core"].as_array() {
                let groups = core
                    .iter()
                    .map(|id| {
                        let id = id
                            .as_u64()
                            .and_then(|id| id.checked_add(1))
                            .context("invalid conflict group")?;
                        Ok(format!("R{id}"))
                    })
                    .collect::<Result<Vec<_>>>()?;
                ensure!(!groups.is_empty(), "empty checked conflict");
                reply.push_str(&format!(
                    " The minimal conflicting rules are {}. Removing any one makes that subset satisfiable.",
                    groups.join(", ")
                ));
            }
            Ok(reply)
        }
        Some("rust") => {
            ensure!(outcome["task"] == LOCK_TASK, "wrong verified Rust task");
            match outcome["passed"].as_bool() {
                Some(true) => {
                    let order = proposal["assign_session"].as_array().context("invalid checked lock order")?;
                    ensure!(order.len() == 2, "invalid checked lock order length");
                    Ok(format!(
                        "Metron accepted the registered lock-order check. Acquire {} before {} in both assign_session and evict_expired.",
                        order[0].as_str().context("invalid first lock")?,
                        order[1].as_str().context("invalid second lock")?,
                    ))
                }
                Some(false) if outcome["witness"]["cycle"] == true => {
                    Ok("Metron rejected the proposed lock order because the opposing acquisition orders permit a deadlock cycle.".into())
                }
                Some(false) => Ok("Metron rejected the proposed lock order.".into()),
                None => anyhow::bail!("missing Rust verdict"),
            }
        }
        _ => anyhow::bail!("unsupported verifier result"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repair_is_the_registered_menu_candidate_and_conflict_is_checker_bound() {
        let rejected = json!({"kind":"rust","task":LOCK_TASK,
            "assign_session":["sessions","state"],"evict_expired":["state","sessions"]});
        let repaired = json!({"kind":"rust","task":LOCK_TASK,
            "assign_session":["state","sessions"],"evict_expired":["state","sessions"]});
        let receipt = json!({"kind":"rust","task":LOCK_TASK,"passed":false,
            "witness":{"required":["state","sessions"],"cycle":true}});
        assert_eq!(repair_candidate(&[rejected, repaired], &receipt), Some(1));
        let reply = format_verified(
            &json!({"kind":"h46a"}),
            &json!({"verdict":"unsat","conflict_core":[0,2]}),
        )
        .unwrap();
        assert!(reply.contains("R1, R3"));
        assert!(reply.contains("Removing any one"));
    }
}
