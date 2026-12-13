//! Custom, concurrent-batched, and delayed-mask OpenAI-compatible inference helpers for Study X-41.
#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use leonardo_lexical::b0_lexical::{FrozenDraft, TickTrace};
use leonardo_lexical::benchmark::PublicPromptCase;
use leonardo_lexical::cir::CirProposal;
use leonardo_lexical::x41::{
    QuotientOutcome, X41JudgeReply, format_witness_judge_prompt, parse_judge_choice,
    witness_judge_json_schema,
};

use crate::http_client::http_post_json;
use crate::mistral_srv::{ChatReply, MistralServer};

pub struct GenParams<'a> {
    pub temperature: f64,
    pub top_p: Option<f64>,
    pub seed: u64,
    pub max_tokens: u32,
    pub schema: Option<(&'a str, &'a Value)>,
    pub timeout_secs: u64,
}

pub(crate) fn parse_http_chat_reply(
    res: anyhow::Result<(u16, Result<Value, String>)>,
    lat_ms: f64,
) -> ChatReply {
    match res {
        Ok((200, Ok(val))) => {
            let raw_output = val
                .get("choices")
                .and_then(|c| c.as_array())
                .and_then(|a| a.first())
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            let usage = val.get("usage");
            let prompt_tokens = usage.and_then(|u| u.get("prompt_tokens")).and_then(|v| v.as_u64());
            let completion_tokens = usage
                .and_then(|u| u.get("completion_tokens"))
                .and_then(|v| v.as_u64());
            ChatReply {
                raw_output,
                latency_ms: lat_ms,
                prompt_tokens,
                completion_tokens,
                error: None,
            }
        }
        Ok((code, Err(body))) => ChatReply {
            raw_output: String::new(),
            latency_ms: lat_ms,
            prompt_tokens: None,
            completion_tokens: None,
            error: Some(format!("http_{code}: {}", &body[..body.len().min(240)])),
        },
        Ok((code, Ok(val))) => {
            let s = val.to_string();
            ChatReply {
                raw_output: String::new(),
                latency_ms: lat_ms,
                prompt_tokens: None,
                completion_tokens: None,
                error: Some(format!("http_{code}: {}", &s[..s.len().min(240)])),
            }
        }
        Err(e) => ChatReply {
            raw_output: String::new(),
            latency_ms: lat_ms,
            prompt_tokens: None,
            completion_tokens: None,
            error: Some(format!("http_err: {e}")),
        },
    }
}

fn build_payload(served_model: &str, style: &str, messages: &[Value], p: &GenParams<'_>) -> Value {
    let mut payload = json!({
        "model": served_model,
        "messages": messages,
        "temperature": p.temperature,
        "max_tokens": p.max_tokens,
        "seed": p.seed,
    });
    if let Some(tp) = p.top_p {
        payload["top_p"] = json!(tp);
    }
    if let Some((name, schema)) = p.schema {
        if style == "response_format" {
            payload["response_format"] = json!({
                "type": "json_schema",
                "json_schema": {"name": name, "schema": schema}
            });
        } else {
            payload["grammar"] = json!({"type": "json_schema", "value": schema});
        }
    }
    payload
}

pub fn complete_custom(
    srv: &mut MistralServer,
    messages: &[Value],
    params: &GenParams<'_>,
) -> ChatReply {
    complete_with_timeout(srv, messages, params, Duration::from_secs(params.timeout_secs))
}

pub(crate) fn complete_with_timeout(
    srv: &mut MistralServer,
    messages: &[Value],
    params: &GenParams<'_>,
    timeout: Duration,
) -> ChatReply {
    let payload = build_payload(srv.served_model(), srv.constrained_style(), messages, params);
    let t0 = Instant::now();
    let res = http_post_json(srv.port(), "/v1/chat/completions", &payload, timeout);
    let lat_ms = t0.elapsed().as_secs_f64() * 1000.0;
    srv.update_peaks();
    parse_http_chat_reply(res, lat_ms)
}

/// Dispatches `specs.len()` concurrent completion HTTP calls sharing the same prompt messages.
pub fn complete_batch_concurrent(
    srv: &mut MistralServer,
    messages: &[Value],
    specs: &[GenParams<'_>],
) -> (Vec<ChatReply>, f64) {
    let port = srv.port();
    let model = srv.served_model().to_string();
    let style = srv.constrained_style().to_string();
    let payloads: Vec<(Value, u64)> = specs
        .iter()
        .map(|s| (build_payload(&model, &style, messages, s), s.timeout_secs))
        .collect();

    let t0 = Instant::now();
    let replies = std::thread::scope(|scope| {
        let handles: Vec<_> = payloads
            .iter()
            .map(|(payload, to_sec)| {
                scope.spawn(move || {
                    let s0 = Instant::now();
                    let res = http_post_json(
                        port,
                        "/v1/chat/completions",
                        payload,
                        Duration::from_secs(*to_sec),
                    );
                    parse_http_chat_reply(res, s0.elapsed().as_secs_f64() * 1000.0)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join().unwrap_or_else(|_| ChatReply {
                    raw_output: String::new(),
                    latency_ms: 0.0,
                    prompt_tokens: None,
                    completion_tokens: None,
                    error: Some("thread panic in concurrent menu batch".to_string()),
                })
            })
            .collect::<Vec<_>>()
    });
    let batch_wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    srv.update_peaks();
    (replies, batch_wall_ms)
}

/// Two-stage delayed mask: unconstrained reasoning scratchpad -> strictly schema-constrained JSON.
pub fn complete_delayed_mask(
    srv: &mut MistralServer,
    sys: &str,
    user: &str,
    cir_schema: &Value,
    cluster_id: &str,
    model_id: &str,
) -> FrozenDraft {
    let stage1_prompt = format!(
        "{user}\n\nFirst, analyze the variables, strict vs inclusive numeric bounds, preconditions, \
         contradictions, or ambiguities step-by-step in 2-4 concise sentences WITHOUT outputting JSON yet:"
    );
    let m1 = [
        json!({"role": "system", "content": sys}),
        json!({"role": "user", "content": stage1_prompt}),
    ];
    let r1 = complete_custom(
        srv,
        &m1,
        &GenParams {
            temperature: 0.0,
            top_p: None,
            seed: 42,
            max_tokens: 96,
            schema: None,
            timeout_secs: 20,
        },
    );
    let t1 = TickTrace {
        tick: 0,
        raw_output: r1.raw_output.clone(),
        latency_ms: r1.latency_ms,
        gate_latency_ms: 0.0,
        prompt_tokens: r1.prompt_tokens,
        completion_tokens: r1.completion_tokens,
        error: r1.error.clone(),
        violation_report: None,
    };
    if r1.error.is_some() {
        return FrozenDraft {
            cluster_id: cluster_id.to_string(),
            model_id: model_id.to_string(),
            decoding_mode: "delayed_mask".to_string(),
            raw_output: String::new(),
            latency_ms: r1.latency_ms,
            prompt_tokens: r1.prompt_tokens,
            completion_tokens: r1.completion_tokens,
            error: r1.error,
            ticks: Some(vec![t1]),
        };
    }

    let m2 = [
        json!({"role": "system", "content": sys}),
        json!({"role": "user", "content": stage1_prompt}),
        json!({"role": "assistant", "content": r1.raw_output}),
        json!({"role": "user", "content": "Now emit ONLY the exact CirProposal JSON matching your analysis:"}),
    ];
    let r2 = complete_custom(
        srv,
        &m2,
        &GenParams {
            temperature: 0.0,
            top_p: None,
            seed: 42,
            max_tokens: 180,
            schema: Some(("cir_proposal", cir_schema)),
            timeout_secs: 20,
        },
    );
    let t2 = TickTrace {
        tick: 1,
        raw_output: r2.raw_output.clone(),
        latency_ms: r2.latency_ms,
        gate_latency_ms: 0.0,
        prompt_tokens: r2.prompt_tokens,
        completion_tokens: r2.completion_tokens,
        error: r2.error.clone(),
        violation_report: None,
    };
    let pt = r2.prompt_tokens;
    let ct = match (r1.completion_tokens, r2.completion_tokens) {
        (Some(a), Some(b)) => Some(a + b),
        (a, b) => a.or(b),
    };
    FrozenDraft {
        cluster_id: cluster_id.to_string(),
        model_id: model_id.to_string(),
        decoding_mode: "delayed_mask".to_string(),
        raw_output: r2.raw_output,
        latency_ms: r1.latency_ms + r2.latency_ms,
        prompt_tokens: pt,
        completion_tokens: ct,
        error: r2.error,
        ticks: Some(vec![t1, t2]),
    }
}

pub fn chat_messages(sys: &str, user: &str) -> [Value; 2] {
    [
        json!({"role": "system", "content": sys}),
        json!({"role": "user", "content": user}),
    ]
}

pub fn reply_to_draft(cid: &str, model_id: &str, mode: &str, r: ChatReply) -> FrozenDraft {
    FrozenDraft {
        cluster_id: cid.to_string(),
        model_id: model_id.to_string(),
        decoding_mode: mode.to_string(),
        raw_output: r.raw_output,
        latency_ms: r.latency_ms,
        prompt_tokens: r.prompt_tokens,
        completion_tokens: r.completion_tokens,
        error: r.error,
        ticks: None,
    }
}

pub fn invoke_witness_judge(
    srv: &mut MistralServer,
    case: &PublicPromptCase,
    q: &QuotientOutcome,
) -> X41JudgeReply {
    let reps: Vec<&CirProposal> = q.classes.iter().map(|c| &c.representative).collect();
    let vote_counts: Vec<usize> = q.classes.iter().map(|c| c.vote_count).collect();
    let candidate_order: Vec<usize> = q.classes.iter().map(|c| c.class_id).collect();
    let witnesses: Vec<_> = q
        .witnesses
        .iter()
        .map(|w| (w.class_a, w.class_b, w.assignment.clone()))
        .collect();
    let abstain_votes = (q.abstains.contradiction_votes, q.abstains.ambiguous_votes);
    let (sys_p, user_p) =
        format_witness_judge_prompt(case, &reps, &vote_counts, &witnesses, abstain_votes);
    let j_schema = witness_judge_json_schema(reps.len());
    let msgs = chat_messages(&sys_p, &user_p);
    let reply = complete_custom(
        srv,
        &msgs,
        &GenParams {
            temperature: 0.0,
            top_p: None,
            seed: 42,
            max_tokens: 24,
            schema: Some(("x41_witness_judge", &j_schema)),
            timeout_secs: 20,
        },
    );
    let parsed_choice = parse_judge_choice(&reply.raw_output);
    X41JudgeReply {
        called: true,
        system_prompt: sys_p,
        user_prompt: user_p,
        candidate_order,
        raw_output: reply.raw_output,
        parsed_choice,
        latency_ms: reply.latency_ms,
        prompt_tokens: reply.prompt_tokens,
        completion_tokens: reply.completion_tokens,
        error: reply.error,
    }
}
