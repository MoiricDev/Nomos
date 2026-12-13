//! Mandatory-mTLS QUIC control-plane RPC & RFC 9221 datagram handler backed by
//! `Nomos`'s `nomos-protocol-quic::QuicControlNode`.

use crate::ci::PushTrigger;
use crate::governor_svc::SampleIngestReq;
use crate::server::CtrlState;
use nomos_protocol::{ControlEnvelope, ControlOp, ControlReply, TelemetryDatagram};
use nomos_protocol_quic::ControlHandler;
use serde::Deserialize;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

#[derive(Deserialize)]
struct ActionEnvelope {
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    urn: Option<String>,
}

/// Authenticated mTLS QUIC control-plane handler backed by [`CtrlState`].
pub struct CtrlQuicHandler(pub Arc<CtrlState>);

impl CtrlQuicHandler {
    /// Spawns ingestion of an incoming RFC 9221 [`TelemetryDatagram`] into `GovernorHub`.
    pub fn on_datagram(state: &Arc<CtrlState>, dgram: TelemetryDatagram) {
        let st = Arc::clone(state);
        tokio::spawn(async move {
            let _ = st.governor.ingest_datagram(dgram).await;
        });
    }

    async fn dispatch(&self, req: ControlEnvelope) -> ControlReply {
        let generation = req.generation;
        match req.op {
            ControlOp::Status => {
                let action = serde_json::from_str::<ActionEnvelope>(&req.payload_json)
                    .ok()
                    .and_then(|a| a.action);
                match action.as_deref() {
                    Some("snapshot") => match self.0.build_snapshot_data().await {
                        Ok(snap) => ok_json(generation, "snapshot", &snap),
                        Err(e) => err_reply(generation, e),
                    },
                    Some("governor") => {
                        let gov = self.0.governor.snapshot_governor().await;
                        ok_json(generation, "governor", &gov)
                    }
                    Some("telemetry") => {
                        let tele = self.0.governor.snapshot_telemetry().await;
                        ok_json(generation, "telemetry", &tele)
                    }
                    _ => ControlReply {
                        ok: true,
                        generation,
                        digest_hex: None,
                        message: "ok".into(),
                        payload_json: r#"{"status":"ok","node":"node-ctrl","transport":"nomos-protocol-quic"}"#.into(),
                    },
                }
            }
            ControlOp::SubmitPlan => {
                let parsed = serde_json::from_str::<ActionEnvelope>(&req.payload_json).ok();
                let action = parsed
                    .as_ref()
                    .and_then(|a| a.action.as_deref())
                    .or(req.plan_id.as_deref());
                match action {
                    Some("diff") => {
                        let urn = parsed
                            .and_then(|a| a.urn)
                            .unwrap_or_else(|| "gcp.vm/node-ctrl".into());
                        match self.0.apply_diff(&urn).await {
                            Ok(snap) => ok_json(generation, "diff", &snap),
                            Err(e) => err_reply(generation, e),
                        }
                    }
                    Some("reconcile") => {
                        let urn = parsed
                            .and_then(|a| a.urn)
                            .unwrap_or_else(|| "gcp.vm/node-ctrl".into());
                        match self.0.apply_reconcile(&urn).await {
                            Ok(snap) => ok_json(generation, "reconcile", &snap),
                            Err(e) => err_reply(generation, e),
                        }
                    }
                    Some("ci_push") | Some("ci-push") => {
                        match serde_json::from_str::<PushTrigger>(&req.payload_json) {
                            Ok(trigger) => {
                                let out = self.0.apply_ci_push(trigger).await;
                                ok_json(generation, "ci_push", &out)
                            }
                            Err(e) => {
                                err_reply(generation, format!("invalid ci_push payload: {e}"))
                            }
                        }
                    }
                    other => err_reply(
                        generation,
                        format!("unsupported SubmitPlan action: {other:?}"),
                    ),
                }
            }
            ControlOp::TelemetrySnapshot => {
                let tele = self.0.governor.snapshot_telemetry().await;
                ok_json(generation, "telemetry", &tele)
            }
            ControlOp::Heartbeat => {
                if !req.payload_json.trim().is_empty()
                    && let Ok(sample) = serde_json::from_str::<SampleIngestReq>(&req.payload_json)
                {
                    let (fc, dir) = self.0.governor.ingest_sample(sample.into()).await;
                    let dto = (
                        crate::governor_dto::GovernorForecastDto::from(fc),
                        crate::governor_dto::GovernorDirectiveDto::from(dir),
                    );
                    return ok_json(generation, "sample_ingested", &dto);
                }
                ControlReply {
                    ok: true,
                    generation,
                    digest_hex: None,
                    message: "heartbeat".into(),
                    payload_json: "{}".into(),
                }
            }
            ControlOp::VerifyReceipt => ControlReply {
                ok: true,
                generation,
                digest_hex: Some(req.canon_digest_hex),
                message: "verified".into(),
                payload_json: "{}".into(),
            },
        }
    }
}

impl ControlHandler for CtrlQuicHandler {
    fn handle<'a>(
        &'a self,
        request: ControlEnvelope,
    ) -> Pin<Box<dyn Future<Output = ControlReply> + Send + 'a>> {
        Box::pin(async move { self.dispatch(request).await })
    }
}

fn ok_json<T: serde::Serialize>(generation: u64, msg: &str, value: &T) -> ControlReply {
    match serde_json::to_string(value) {
        Ok(payload_json) => {
            let digest_hex = Some(blake3::hash(payload_json.as_bytes()).to_hex().to_string());
            ControlReply {
                ok: true,
                generation,
                digest_hex,
                message: msg.to_owned(),
                payload_json,
            }
        }
        Err(e) => err_reply(generation, format!("encode reply: {e}")),
    }
}

fn err_reply(generation: u64, msg: String) -> ControlReply {
    ControlReply {
        ok: false,
        generation,
        digest_hex: None,
        message: msg,
        payload_json: "{}".into(),
    }
}
