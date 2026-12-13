use crate::snapshot::TargetSnapshot;
use crate::ui_forwarder::{ForwardPriority, ForwardRoute, GovernorForwardDecision};
use fabric_telemetry::FabricBundle;
use green_reconciler::governor::{
    GovernorConfig, GovernorDirective, GovernorForecast, PressureTier, ResourceSample,
    ServiceGovernor,
};

/// Zero-subprocess kernel/cgroups pressure sample read from Linux procfs (`/proc/meminfo` + PSI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostPressureSample {
    pub mem_used_kib: u64,
    pub mem_limit_kib: u64,
    pub psi_cpu: u16,
    pub psi_mem: u16,
    pub psi_io: u16,
}

/// Predictive cockpit UI governor backed by unified `nomos-core::governor::ServiceGovernor`.
pub struct UiGovernorState {
    governor: ServiceGovernor,
    pub last_forecast: Option<GovernorForecast>,
    pub last_directive: GovernorDirective,
    pub window_focused: bool,
    last_mem_used_kib: u64,
    last_mem_limit_kib: u64,
    last_psi_cpu: u16,
    last_psi_mem: u16,
    last_psi_io: u16,
    sample_ts_ms: u64,
}

impl Default for UiGovernorState {
    fn default() -> Self {
        let mut gov = ServiceGovernor::new(GovernorConfig::default());
        let initial = ResourceSample {
            timestamp_ns: 0,
            memory_used_bytes: 64 * 1024 * 1024,
            memory_total_bytes: 512 * 1024 * 1024,
            ..ResourceSample::default()
        };
        let (fc, dir) = gov.observe(&initial);
        Self {
            governor: gov,
            last_forecast: Some(fc),
            last_directive: dir,
            window_focused: true,
            last_mem_used_kib: 64 * 1024,
            last_mem_limit_kib: 512 * 1024,
            last_psi_cpu: 0,
            last_psi_mem: 0,
            last_psi_io: 0,
            sample_ts_ms: 0,
        }
    }
}

impl UiGovernorState {
    pub fn on_fabric_bundle(&mut self, bundle: &FabricBundle) {
        self.sample_ts_ms = bundle
            .snapshot
            .as_ref()
            .map(|s| s.timestamp_unix_ms)
            .filter(|&ts| ts > self.sample_ts_ms)
            .unwrap_or_else(|| self.sample_ts_ms.saturating_add(5_000));

        if let Some(snap) = &bundle.snapshot {
            let total_kib = snap.memory.mem_total_bytes / 1024;
            let avail_kib = snap.memory.mem_available_bytes / 1024;
            self.last_mem_limit_kib = total_kib.max(1);
            self.last_mem_used_kib = total_kib.saturating_sub(avail_kib);
            self.last_psi_cpu = ((snap.psi.cpu_some.avg10 * 10.0).round() as u16).min(1000);
            self.last_psi_mem = ((snap.psi.memory_some.avg10 * 10.0).round() as u16).min(1000);
            self.last_psi_io = ((snap.psi.io_some.avg10 * 10.0).round() as u16).min(1000);
        }
        self.recompute();
    }

    pub fn on_host_pressure(&mut self, sample: HostPressureSample) {
        self.sample_ts_ms = self.sample_ts_ms.saturating_add(4_000);
        self.last_mem_limit_kib = sample.mem_limit_kib.max(1);
        self.last_mem_used_kib = sample.mem_used_kib.min(self.last_mem_limit_kib);
        self.last_psi_cpu = sample.psi_cpu.min(1000);
        self.last_psi_mem = sample.psi_mem.min(1000);
        self.last_psi_io = sample.psi_io.min(1000);
        self.recompute();
    }

    pub fn on_focus_changed(&mut self, focused: bool) {
        if self.window_focused != focused {
            self.window_focused = focused;
            self.sample_ts_ms = self.sample_ts_ms.saturating_add(250);
            self.recompute();
        }
    }

    pub fn frame_interval_ms(&self) -> u64 {
        if !self.window_focused {
            return 0;
        }
        match self.last_directive.tier {
            PressureTier::Normal => 33,
            PressureTier::Elevated => 66,
            PressureTier::High => 125,
            PressureTier::Critical => 0,
        }
    }

    pub fn low_detail_mode(&self) -> bool {
        matches!(
            self.last_directive.tier,
            PressureTier::High | PressureTier::Critical
        )
    }

    pub fn poll_interval_ms(&self) -> u64 {
        if !self.window_focused {
            return 30_000;
        }
        match self.last_directive.tier {
            PressureTier::Normal => 15_000,
            PressureTier::Elevated => 30_000,
            PressureTier::High => 45_000,
            PressureTier::Critical => 60_000,
        }
    }

    pub fn shed_optional_probes(&self) -> bool {
        self.last_directive.shed_background
    }

    pub fn tier(&self) -> PressureTier {
        self.last_directive.tier
    }

    /// Evaluates whether a Service App UI forward should probe live, serve TTL cache, or shed.
    pub fn decide_forward(
        &self,
        route: &ForwardRoute,
        cached_age_ms: Option<u64>,
        force: bool,
    ) -> GovernorForwardDecision {
        let tier = self.last_directive.tier;
        if !force && let Some(age) = cached_age_ms {
            let scale = match tier {
                PressureTier::Normal => 1,
                PressureTier::Elevated => 2,
                PressureTier::High => 4,
                PressureTier::Critical => 8,
            };
            if age < route.cache_ttl_ms.saturating_mul(scale) {
                return GovernorForwardDecision::ServeCached {
                    reason: "governor TTL cache hit",
                };
            }
        }
        match tier {
            PressureTier::Critical => {
                if route.priority != ForwardPriority::Critical {
                    GovernorForwardDecision::ShedToDeclarative {
                        reason: "critical contention shed",
                    }
                } else {
                    GovernorForwardDecision::AllowLive {
                        timeout_ms: route.timeout_ms.min(250),
                    }
                }
            }
            PressureTier::High => {
                if route.priority == ForwardPriority::Background {
                    GovernorForwardDecision::ShedToDeclarative {
                        reason: "high pressure shed",
                    }
                } else {
                    GovernorForwardDecision::AllowLive {
                        timeout_ms: route.timeout_ms.min(350),
                    }
                }
            }
            PressureTier::Elevated => GovernorForwardDecision::AllowLive {
                timeout_ms: route.timeout_ms.min(450),
            },
            PressureTier::Normal => GovernorForwardDecision::AllowLive {
                timeout_ms: route.timeout_ms,
            },
        }
    }

    pub fn status_label(&self, animating: bool) -> String {
        let cadence = if animating {
            match self.frame_interval_ms() {
                0 => "0Hz",
                1..=36 => "30Hz",
                37..=70 => "15Hz",
                _ => "8Hz",
            }
        } else {
            "0Hz"
        };
        let poll_s = self.poll_interval_ms() / 1000;
        let lod = if self.low_detail_mode() {
            " · LOD"
        } else {
            ""
        };
        let eta = self
            .last_forecast
            .and_then(|f| f.eta_mem_high_secs)
            .map_or_else(String::new, |s| format!(" · eta {s}s"));
        let tier_label = match self.last_directive.tier {
            PressureTier::Normal => "Normal",
            PressureTier::Elevated => "Elevated",
            PressureTier::High => "High",
            PressureTier::Critical => "Critical",
        };
        format!("GOV {tier_label} · {cadence} · {poll_s}s{lod}{eta}")
    }

    fn recompute(&mut self) {
        let sample = ResourceSample {
            timestamp_ns: self.sample_ts_ms.saturating_mul(1_000_000),
            cpu_some_avg10_bps: self.last_psi_cpu.saturating_mul(10).min(10_000),
            cpu_full_avg10_bps: 0,
            mem_some_avg10_bps: self.last_psi_mem.saturating_mul(10).min(10_000),
            mem_full_avg10_bps: 0,
            io_some_avg10_bps: self.last_psi_io.saturating_mul(10).min(10_000),
            io_full_avg10_bps: 0,
            memory_used_bytes: self.last_mem_used_kib.saturating_mul(1024),
            memory_total_bytes: self.last_mem_limit_kib.saturating_mul(1024),
        };
        let (fc, dir) = self.governor.observe(&sample);
        self.last_forecast = Some(fc);
        self.last_directive = dir;
    }
}

pub(crate) fn pick_adjacent_urn(
    visible: &[&TargetSnapshot],
    selected_urn: &str,
    delta: isize,
) -> Option<String> {
    if visible.is_empty() {
        return None;
    }
    let idx = visible
        .iter()
        .position(|t| t.urn == selected_urn)
        .unwrap_or(0);
    let next = (idx as isize + delta).rem_euclid(visible.len() as isize) as usize;
    Some(visible[next].urn.clone())
}

pub(crate) fn pick_default_urn(targets: &[TargetSnapshot]) -> String {
    targets
        .iter()
        .find(|t| t.urn == "gcp.vm/node-ctrl")
        .or_else(|| targets.first())
        .map(|t| t.urn.clone())
        .unwrap_or_default()
}
