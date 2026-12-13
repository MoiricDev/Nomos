//! Private serde wire DTOs for QUIC control-plane RPC and telemetry datagrams.

use nomos_protocol::{ControlEnvelope, ControlOp, ControlReply, TelemetryDatagram};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ControlOpDto {
    Status,
    SubmitPlan,
    VerifyReceipt,
    Heartbeat,
    TelemetrySnapshot,
}

impl From<ControlOp> for ControlOpDto {
    fn from(op: ControlOp) -> Self {
        match op {
            ControlOp::Status => Self::Status,
            ControlOp::SubmitPlan => Self::SubmitPlan,
            ControlOp::VerifyReceipt => Self::VerifyReceipt,
            ControlOp::Heartbeat => Self::Heartbeat,
            ControlOp::TelemetrySnapshot => Self::TelemetrySnapshot,
        }
    }
}

impl From<ControlOpDto> for ControlOp {
    fn from(dto: ControlOpDto) -> Self {
        match dto {
            ControlOpDto::Status => Self::Status,
            ControlOpDto::SubmitPlan => Self::SubmitPlan,
            ControlOpDto::VerifyReceipt => Self::VerifyReceipt,
            ControlOpDto::Heartbeat => Self::Heartbeat,
            ControlOpDto::TelemetrySnapshot => Self::TelemetrySnapshot,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct ControlEnvelopeDto {
    pub op: ControlOpDto,
    pub plan_id: Option<String>,
    pub generation: u64,
    pub canon_digest_hex: String,
    pub payload_json: String,
}

impl From<&ControlEnvelope> for ControlEnvelopeDto {
    fn from(env: &ControlEnvelope) -> Self {
        Self {
            op: env.op.into(),
            plan_id: env.plan_id.clone(),
            generation: env.generation,
            canon_digest_hex: env.canon_digest_hex.clone(),
            payload_json: env.payload_json.clone(),
        }
    }
}

impl From<ControlEnvelopeDto> for ControlEnvelope {
    fn from(dto: ControlEnvelopeDto) -> Self {
        Self {
            op: dto.op.into(),
            plan_id: dto.plan_id,
            generation: dto.generation,
            canon_digest_hex: dto.canon_digest_hex,
            payload_json: dto.payload_json,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct ControlReplyDto {
    pub ok: bool,
    pub generation: u64,
    pub digest_hex: Option<String>,
    pub message: String,
    pub payload_json: String,
}

impl From<&ControlReply> for ControlReplyDto {
    fn from(reply: &ControlReply) -> Self {
        Self {
            ok: reply.ok,
            generation: reply.generation,
            digest_hex: reply.digest_hex.clone(),
            message: reply.message.clone(),
            payload_json: reply.payload_json.clone(),
        }
    }
}

impl From<ControlReplyDto> for ControlReply {
    fn from(dto: ControlReplyDto) -> Self {
        Self {
            ok: dto.ok,
            generation: dto.generation,
            digest_hex: dto.digest_hex,
            message: dto.message,
            payload_json: dto.payload_json,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct TelemetryDatagramDto {
    pub node: String,
    pub generation: u64,
    pub seq: u64,
    pub cpu_pressure_bps: u16,
    pub memory_pressure_bps: u16,
    pub io_pressure_bps: u16,
    pub active_leases: u32,
}

impl From<&TelemetryDatagram> for TelemetryDatagramDto {
    fn from(dg: &TelemetryDatagram) -> Self {
        Self {
            node: dg.node.clone(),
            generation: dg.generation,
            seq: dg.seq,
            cpu_pressure_bps: dg.cpu_pressure_bps,
            memory_pressure_bps: dg.memory_pressure_bps,
            io_pressure_bps: dg.io_pressure_bps,
            active_leases: dg.active_leases,
        }
    }
}

impl From<TelemetryDatagramDto> for TelemetryDatagram {
    fn from(dto: TelemetryDatagramDto) -> Self {
        Self {
            node: dto.node,
            generation: dto.generation,
            seq: dto.seq,
            cpu_pressure_bps: dto.cpu_pressure_bps,
            memory_pressure_bps: dto.memory_pressure_bps,
            io_pressure_bps: dto.io_pressure_bps,
            active_leases: dto.active_leases,
        }
    }
}
