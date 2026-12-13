//! Wire JSON DTOs bridging `nomos-core`'s zero-dep `#![no_std]` governor
//! and `nomos-protocol`'s `QuicStats` over HTTP/SSE/QUIC endpoints.

use crate::secrets_posture::SecretsPosture;
use green_reconciler::governor::{
    ClassBudget, GovernorDirective, GovernorForecast, GovernorReason, PressureTier, ResourceSample,
    ServiceClass,
};
use nomos_protocol::QuicStats;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PressureTierDto {
    Normal,
    Elevated,
    High,
    Critical,
}

impl From<PressureTier> for PressureTierDto {
    fn from(t: PressureTier) -> Self {
        match t {
            PressureTier::Normal => Self::Normal,
            PressureTier::Elevated => Self::Elevated,
            PressureTier::High => Self::High,
            PressureTier::Critical => Self::Critical,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GovernorReasonDto {
    Healthy,
    CpuPsiHigh,
    MemoryPsiHigh,
    IoPsiHigh,
    MemoryHeadroomLow,
    PredictiveSlope,
    CooldownHold,
}

impl From<GovernorReason> for GovernorReasonDto {
    fn from(r: GovernorReason) -> Self {
        match r {
            GovernorReason::Healthy => Self::Healthy,
            GovernorReason::CpuPsiHigh => Self::CpuPsiHigh,
            GovernorReason::MemoryPsiHigh => Self::MemoryPsiHigh,
            GovernorReason::IoPsiHigh => Self::IoPsiHigh,
            GovernorReason::MemoryHeadroomLow => Self::MemoryHeadroomLow,
            GovernorReason::PredictiveSlope => Self::PredictiveSlope,
            GovernorReason::CooldownHold => Self::CooldownHold,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceClassDto {
    Control,
    Interactive,
    Batch,
    Background,
}

impl From<ServiceClass> for ServiceClassDto {
    fn from(c: ServiceClass) -> Self {
        match c {
            ServiceClass::Control => Self::Control,
            ServiceClass::Interactive => Self::Interactive,
            ServiceClass::Batch => Self::Batch,
            ServiceClass::Background => Self::Background,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct SampleIngestReq {
    pub timestamp_ns: u64,
    #[serde(default)]
    pub cpu_some_avg10_bps: u16,
    #[serde(default)]
    pub cpu_full_avg10_bps: u16,
    #[serde(default)]
    pub mem_some_avg10_bps: u16,
    #[serde(default)]
    pub mem_full_avg10_bps: u16,
    #[serde(default)]
    pub io_some_avg10_bps: u16,
    #[serde(default)]
    pub io_full_avg10_bps: u16,
    #[serde(default)]
    pub memory_used_bytes: u64,
    #[serde(default)]
    pub memory_total_bytes: u64,
}

impl From<SampleIngestReq> for ResourceSample {
    fn from(r: SampleIngestReq) -> Self {
        Self {
            timestamp_ns: r.timestamp_ns,
            cpu_some_avg10_bps: r.cpu_some_avg10_bps,
            cpu_full_avg10_bps: r.cpu_full_avg10_bps,
            mem_some_avg10_bps: r.mem_some_avg10_bps,
            mem_full_avg10_bps: r.mem_full_avg10_bps,
            io_some_avg10_bps: r.io_some_avg10_bps,
            io_full_avg10_bps: r.io_full_avg10_bps,
            memory_used_bytes: r.memory_used_bytes,
            memory_total_bytes: r.memory_total_bytes,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ClassBudgetDto {
    pub service_class: ServiceClassDto,
    pub cpu_weight: u16,
    pub cpu_quota_pct: u16,
    pub memory_high_pct: u16,
    pub io_weight: u16,
    pub max_concurrency: u16,
}

impl From<ClassBudget> for ClassBudgetDto {
    fn from(b: ClassBudget) -> Self {
        Self {
            service_class: b.service_class.into(),
            cpu_weight: b.cpu_weight,
            cpu_quota_pct: b.cpu_quota_pct,
            memory_high_pct: b.memory_high_pct,
            io_weight: b.io_weight,
            max_concurrency: b.max_concurrency,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GovernorForecastDto {
    pub tier: PressureTierDto,
    pub reason: GovernorReasonDto,
    pub ewma_cpu_bps: u16,
    pub ewma_mem_bps: u16,
    pub ewma_io_bps: u16,
    pub predicted_cpu_bps: u16,
    pub predicted_mem_bps: u16,
    pub memory_ratio_bps: u16,
    pub mem_slope_bytes_per_sec: i64,
    pub eta_mem_high_secs: Option<u32>,
    pub eta_oom_secs: Option<u32>,
    pub concurrency_scale_bps: u16,
}

impl From<GovernorForecast> for GovernorForecastDto {
    fn from(f: GovernorForecast) -> Self {
        Self {
            tier: f.tier.into(),
            reason: f.reason.into(),
            ewma_cpu_bps: f.ewma_cpu_bps,
            ewma_mem_bps: f.ewma_mem_bps,
            ewma_io_bps: f.ewma_io_bps,
            predicted_cpu_bps: f.predicted_cpu_bps,
            predicted_mem_bps: f.predicted_mem_bps,
            memory_ratio_bps: f.memory_ratio_bps,
            mem_slope_bytes_per_sec: f.mem_slope_bytes_per_sec,
            eta_mem_high_secs: f.eta_mem_high_secs,
            eta_oom_secs: f.eta_oom_secs,
            concurrency_scale_bps: f.concurrency_scale_bps,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GovernorDirectiveDto {
    pub tier: PressureTierDto,
    pub reason: GovernorReasonDto,
    pub generation: u64,
    pub admit_batch: bool,
    pub shed_background: bool,
    pub budgets: [ClassBudgetDto; 4],
}

impl From<GovernorDirective> for GovernorDirectiveDto {
    fn from(d: GovernorDirective) -> Self {
        Self {
            tier: d.tier.into(),
            reason: d.reason.into(),
            generation: d.generation,
            admit_batch: d.admit_batch,
            shed_background: d.shed_background,
            budgets: d.budgets.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GovernorResponse {
    pub forecast: GovernorForecastDto,
    pub directive: GovernorDirectiveDto,
    pub quic: QuicStats,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UiForwardRouteSpec {
    pub service: String,
    pub tab_title: String,
    pub mode: String,
    pub api_uri: String,
    pub web_url: Option<String>,
    pub priority: String,
    pub cache_ttl_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiRoutesResponse {
    pub tier: PressureTierDto,
    pub routes: Vec<UiForwardRouteSpec>,
}

#[derive(Debug, Clone, Default)]
pub struct RemoteCustodySnapshot {
    pub endpoint: String,
    pub online: bool,
    pub authority: Option<String>,
    pub frontiers: BTreeMap<String, u64>,
    pub error: Option<String>,
    pub consecutive_failures: u8,
    pub backoff_skips: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TelemetryResponse {
    pub online: bool,
    pub source_desc: String,
    pub ts_ms: u64,
    pub mem_total_bytes: u64,
    pub mem_available_bytes: u64,
    pub psi_cpu_avg10: f64,
    pub psi_mem_avg10: f64,
    pub psi_io_avg10: f64,
    pub custody_records: u64,
    pub watermark_lag: u64,
    pub top_blame: String,
    pub quic: QuicStats,
    #[serde(default)]
    pub canonical_endpoint: Option<String>,
    #[serde(default)]
    pub canonical_authority: Option<String>,
    #[serde(default)]
    pub canonical_online: bool,
    #[serde(default)]
    pub canonical_frontiers: BTreeMap<String, u64>,
    #[serde(default)]
    pub canonical_error: Option<String>,
    #[serde(default)]
    pub secrets: SecretsPosture,
}
