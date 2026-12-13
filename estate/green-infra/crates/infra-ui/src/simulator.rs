use crate::sim_live::LiveProbeReport;
use crate::sim_types::{
    EdgePulse, LiveProofStats, PulseKind, SimSnapshotCtx, build_sim_snapshot, pick_drift_target,
    spawn_cascade, spawn_edges,
};
use crate::snapshot::{ClusterSnapshot, LogEntry};
use green_reconciler::NodeIndex;
use green_reconciler::engine::{
    DomainCommand, DomainEvent, Generation, MonoTime, ReconcilerCore, Routed,
};
use green_reconciler::topology::{ResourceMeta, build_green_infra_topology};
use petgraph::Direction;
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone)]
struct InFlightOp {
    node_idx: NodeIndex,
    generation: Generation,
    is_inspect: bool,
    effective_spec_hash: [u8; 32],
    started_ms: u64,
    progress: f32,
    timeout_armed: bool,
}

/// Interactive cluster simulator driven directly by `ReconcilerCore` + live IPv6 proof telemetry.
pub struct SimulationEngine {
    pub project_id: String,
    core: ReconcilerCore,
    specs: BTreeMap<String, ResourceMeta>,
    total_monthly_cents: u32,
    pub mono_ms: u64,
    pub playing: bool,
    pub ambient_traffic: bool,
    pub wal_fsyncs: usize,
    boot_epoch: u64,
    active_ops: BTreeMap<String, InFlightOp>,
    armed_zombie_urn: Option<String>,
    pub pulses: Vec<EdgePulse>,
    pub convergence_history: VecDeque<usize>,
    pub rtt_history: VecDeque<u64>,
    pub proof: LiveProofStats,
    node_rtts: BTreeMap<String, u64>,
    node_apply_ms: BTreeMap<String, u64>,
    pub logs: Vec<LogEntry>,
    sample_accum_ms: u64,
    traffic_accum_ms: u64,
    state_epoch: u64,
}

impl SimulationEngine {
    pub fn new(project_id: &str) -> Result<Self, String> {
        let topo = build_green_infra_topology(project_id).map_err(|e| e.to_string())?;
        let core = ReconcilerCore::new(topo.graph, 4, 1).map_err(|e| e.to_string())?;
        let mut engine = Self {
            project_id: topo.project_id,
            core,
            specs: topo.specs,
            total_monthly_cents: topo.total_monthly_cents,
            mono_ms: 0,
            playing: true,
            ambient_traffic: false,
            wal_fsyncs: 0,
            boot_epoch: 1,
            active_ops: BTreeMap::new(),
            armed_zombie_urn: None,
            pulses: Vec::new(),
            convergence_history: VecDeque::from([0]),
            rtt_history: VecDeque::new(),
            proof: LiveProofStats::default(),
            node_rtts: BTreeMap::new(),
            node_apply_ms: BTreeMap::new(),
            logs: Vec::new(),
            sample_accum_ms: 0,
            traffic_accum_ms: 0,
            state_epoch: 1,
        };
        engine.step_reconciler(Vec::new());
        engine.push_log(
            "0ms",
            "cluster",
            "SIM",
            "Simulation initialized (max_concurrency=4)",
        );
        Ok(engine)
    }

    pub fn state_epoch(&self) -> u64 {
        self.state_epoch
    }

    fn mark_dirty(&mut self) {
        self.state_epoch = self.state_epoch.wrapping_add(1);
    }

    pub fn summary_converged(&self) -> (usize, usize) {
        let s = self.core.summary();
        (s.converged, s.total)
    }

    pub fn op_progress(&self, urn: &str) -> Option<f32> {
        self.active_ops.get(urn).map(|o| o.progress)
    }

    /// True only while simulation work, pulses, or explicit ambient traffic require animation frames.
    pub fn has_active_work(&self) -> bool {
        !self.active_ops.is_empty()
            || !self.pulses.is_empty()
            || (self.playing && self.core.summary().converged < self.core.summary().total)
            || self.ambient_traffic
    }

    /// Advances pulses and simulation timers, bumping `state_epoch` only when
    /// snapshot-visible reconciler state or logs change.
    pub fn tick(&mut self, dt_ms: u64) {
        let step_p = (dt_ms as f32) / 560.0;
        for pulse in &mut self.pulses {
            pulse.progress += step_p;
        }
        self.pulses.retain(|p| p.progress < 1.0);
        if !self.playing {
            return;
        }
        self.mono_ms = self.mono_ms.saturating_add(dt_ms);
        self.sample_accum_ms = self.sample_accum_ms.saturating_add(dt_ms);

        let mut events = Vec::new();
        let mut finished = Vec::new();
        for (urn, op) in &mut self.active_ops {
            let speed = if op.is_inspect { 1.15 } else { 0.72 };
            op.progress = (op.progress + (dt_ms as f32 / 1000.0) * speed).min(1.0);
            if op.timeout_armed && op.progress >= 0.45 {
                events.push(Routed {
                    node: op.node_idx,
                    generation: op.generation,
                    payload: DomainEvent::OpTimedOut,
                });
                finished.push((urn.clone(), false, op.is_inspect));
            } else if op.progress >= 1.0 {
                let payload = if op.is_inspect {
                    DomainEvent::InspectConfirmedExists {
                        actual_checksum: op.effective_spec_hash,
                    }
                } else {
                    DomainEvent::OpSucceeded {
                        actual_checksum: op.effective_spec_hash,
                    }
                };
                self.node_apply_ms.insert(
                    urn.clone(),
                    self.mono_ms.saturating_sub(op.started_ms).max(1),
                );
                events.push(Routed {
                    node: op.node_idx,
                    generation: op.generation,
                    payload,
                });
                finished.push((urn.clone(), true, op.is_inspect));
            }
        }
        if !finished.is_empty() {
            self.mark_dirty();
        }
        for (urn, ok, was_inspect) in finished {
            if let Some(op) = self.active_ops.remove(&urn)
                && ok
            {
                let kind = if was_inspect {
                    PulseKind::Recover
                } else {
                    PulseKind::Converge
                };
                spawn_edges(
                    &self.core,
                    op.node_idx,
                    Direction::Outgoing,
                    kind,
                    &mut self.pulses,
                );
            }
        }
        if !events.is_empty() || self.core.summary().runnable > 0 || self.core.summary().backoff > 0
        {
            self.step_reconciler(events);
        }
        if self.sample_accum_ms >= 220 {
            self.sample_accum_ms = 0;
            self.record_convergence_sample();
        }
        let s = self.core.summary();
        if self.ambient_traffic && s.total > 0 && s.converged == s.total {
            self.traffic_accum_ms = self.traffic_accum_ms.saturating_add(dt_ms);
            if self.traffic_accum_ms >= 1100 {
                self.traffic_accum_ms = 0;
                for (a, b) in [
                    ("wg.peer/node-ctrl", "wg.peer/node-observability"),
                    ("wg.peer/node-vcs", "wg.peer/node-observability"),
                    ("gcp.vm/node-observability", "wg.peer/node-observability"),
                    ("wg.peer/node-vcs", "drive.store/green-infra-packed"),
                ] {
                    self.pulses.push(EdgePulse {
                        from_urn: a.into(),
                        to_urn: b.into(),
                        progress: 0.0,
                        kind: PulseKind::Traffic,
                    });
                }
            }
        }
    }

    pub fn step_once(&mut self) {
        self.mono_ms = self.mono_ms.saturating_add(250);
        if let Some(first_urn) = self.active_ops.keys().next().cloned()
            && let Some(op) = self.active_ops.remove(&first_urn)
        {
            let payload = if op.timeout_armed {
                DomainEvent::OpTimedOut
            } else if op.is_inspect {
                DomainEvent::InspectConfirmedExists {
                    actual_checksum: op.effective_spec_hash,
                }
            } else {
                DomainEvent::OpSucceeded {
                    actual_checksum: op.effective_spec_hash,
                }
            };
            if !op.timeout_armed {
                let kind = if op.is_inspect {
                    PulseKind::Recover
                } else {
                    PulseKind::Converge
                };
                spawn_edges(
                    &self.core,
                    op.node_idx,
                    Direction::Outgoing,
                    kind,
                    &mut self.pulses,
                );
            }
            self.step_reconciler(vec![Routed {
                node: op.node_idx,
                generation: op.generation,
                payload,
            }]);
        } else {
            self.step_reconciler(Vec::new());
        }
        self.record_convergence_sample();
    }

    pub fn inject_drift(&mut self, preferred_urn: &str) {
        let Some(idx) = pick_drift_target(&self.core, preferred_urn) else {
            return;
        };
        let urn = self.core.graph()[idx].urn.clone();
        let gen_token = self.core.graph()[idx].generation;
        self.active_ops.remove(&urn);
        self.push_log(
            &format!("{}ms", self.mono_ms),
            &urn,
            "WARN",
            "Injected DriftDetected: Merkle-DAG cascade",
        );
        spawn_cascade(&self.core, idx, PulseKind::DriftWave, &mut self.pulses);
        self.step_reconciler(vec![Routed {
            node: idx,
            generation: gen_token,
            payload: DomainEvent::DriftDetected {
                actual_checksum: [0xD4; 32],
            },
        }]);
        self.record_convergence_sample();
    }

    pub fn inject_fault_and_zombie(&mut self, preferred_urn: &str) {
        let active_key = self
            .active_ops
            .iter()
            .find(|(u, op)| u.as_str() == preferred_urn && !op.is_inspect)
            .or_else(|| self.active_ops.iter().find(|(_, op)| !op.is_inspect))
            .map(|(u, _)| u.clone());

        if let Some(urn) = active_key
            && let Some(op) = self.active_ops.remove(&urn)
        {
            self.push_log(
                &format!("{}ms", self.mono_ms),
                &urn,
                "WARN",
                "Timeout -> Suspect -> InspectByIdempotencyKey",
            );
            spawn_edges(
                &self.core,
                op.node_idx,
                Direction::Outgoing,
                PulseKind::Recover,
                &mut self.pulses,
            );
            self.step_reconciler(vec![Routed {
                node: op.node_idx,
                generation: op.generation,
                payload: DomainEvent::OpTimedOut,
            }]);
            self.record_convergence_sample();
            return;
        }
        if let Some(idx) = pick_drift_target(&self.core, preferred_urn) {
            let urn = self.core.graph()[idx].urn.clone();
            self.armed_zombie_urn = Some(urn.clone());
            self.playing = true;
            self.inject_drift(&urn);
        }
    }

    pub fn apply_live_probe_result(&mut self, report: &LiveProbeReport) {
        self.proof.record_report(report);
        self.rtt_history.push_back(report.rtt_ms);
        while self.rtt_history.len() > 24 {
            self.rtt_history.pop_front();
        }
        for urn in [
            "gcp.vm/node-ctrl",
            "gcp.vm/node-vcs",
            "gcp.vm/node-observability",
        ] {
            self.node_rtts.insert(urn.into(), report.rtt_ms);
        }
        let ts = format!("{}ms", self.mono_ms);
        for line in &report.log_lines {
            self.push_log(&ts, "gcp.vm/node-ctrl", "LIVE", line);
        }
        for (a, b) in [
            ("gcp.vm/node-ctrl", "wg.peer/node-ctrl"),
            ("wg.peer/node-ctrl", "wg.peer/node-cockpit"),
            ("wg.peer/node-ctrl", "wg.peer/node-vcs"),
            ("wg.peer/node-vcs", "drive.store/green-infra-packed"),
            ("wg.peer/node-ctrl", "wg.peer/node-observability"),
            ("gcp.vm/node-observability", "wg.peer/node-observability"),
        ] {
            self.pulses.push(EdgePulse {
                from_urn: a.into(),
                to_urn: b.into(),
                progress: 0.0,
                kind: PulseKind::Traffic,
            });
        }
    }

    pub fn reset(&mut self) -> Result<(), String> {
        self.boot_epoch = self.boot_epoch.saturating_add(1);
        let topo = build_green_infra_topology(&self.project_id).map_err(|e| e.to_string())?;
        self.core =
            ReconcilerCore::new(topo.graph, 4, self.boot_epoch).map_err(|e| e.to_string())?;
        self.active_ops.clear();
        self.pulses.clear();
        self.convergence_history = VecDeque::from([0]);
        self.node_apply_ms.clear();
        self.mono_ms = 0;
        self.playing = true;
        self.step_reconciler(Vec::new());
        self.push_log(
            "0ms",
            "cluster",
            "SIM",
            &format!("Reset simulation (boot_epoch={})", self.boot_epoch),
        );
        Ok(())
    }

    pub fn to_snapshot(&self) -> ClusterSnapshot {
        build_sim_snapshot(SimSnapshotCtx {
            project_id: &self.project_id,
            total_monthly_cents: self.total_monthly_cents,
            wal_fsyncs: self.wal_fsyncs,
            core: &self.core,
            specs: &self.specs,
            node_rtts: &self.node_rtts,
            node_apply_ms: &self.node_apply_ms,
            logs: &self.logs,
        })
    }

    fn step_reconciler(&mut self, events: Vec<Routed<DomainEvent>>) {
        let had_events = !events.is_empty();
        let out = self.core.step_batch(events, MonoTime(self.mono_ms));
        if !out.wal_deltas.is_empty() {
            self.wal_fsyncs += 1;
        }
        if had_events || !out.wal_deltas.is_empty() || !out.commands.is_empty() {
            self.mark_dirty();
        }
        let ts = format!("{}ms", self.mono_ms);
        for cmd in out.commands {
            match cmd.payload {
                DomainCommand::CancelInFlight => {
                    self.active_ops.retain(|_, op| op.node_idx != cmd.node);
                }
                DomainCommand::InspectByIdempotencyKey { urn, .. } => {
                    let eff = self.core.graph()[cmd.node].effective_spec_hash;
                    self.active_ops.insert(
                        urn.clone(),
                        InFlightOp {
                            node_idx: cmd.node,
                            generation: cmd.generation,
                            is_inspect: true,
                            effective_spec_hash: eff,
                            started_ms: self.mono_ms,
                            progress: 0.0,
                            timeout_armed: false,
                        },
                    );
                    self.push_log(
                        &ts,
                        &urn,
                        "INSPECT",
                        "InspectByIdempotencyKey resolving Suspect node",
                    );
                }
                DomainCommand::ExecuteOp {
                    urn,
                    op,
                    effective_spec_hash,
                    ..
                } => {
                    let timeout_armed = self.armed_zombie_urn.as_deref() == Some(urn.as_str());
                    if timeout_armed {
                        self.armed_zombie_urn = None;
                    }
                    self.active_ops.insert(
                        urn.clone(),
                        InFlightOp {
                            node_idx: cmd.node,
                            generation: cmd.generation,
                            is_inspect: false,
                            effective_spec_hash,
                            started_ms: self.mono_ms,
                            progress: 0.0,
                            timeout_armed,
                        },
                    );
                    spawn_edges(
                        &self.core,
                        cmd.node,
                        Direction::Incoming,
                        PulseKind::Converge,
                        &mut self.pulses,
                    );
                    self.push_log(
                        &ts,
                        &urn,
                        "EXEC",
                        &format!("{op:?} gen {}", cmd.generation.0),
                    );
                }
            }
        }
    }

    fn record_convergence_sample(&mut self) {
        let converged = self.core.summary().converged;
        self.convergence_history.push_back(converged);
        while self.convergence_history.len() > 48 {
            self.convergence_history.pop_front();
        }
    }

    fn push_log(&mut self, timestamp: &str, urn: &str, level: &str, message: &str) {
        self.logs.push(LogEntry {
            timestamp: timestamp.into(),
            urn: urn.into(),
            level: level.into(),
            message: message.into(),
        });
        if self.logs.len() > 200 {
            let drain = self.logs.len() - 200;
            self.logs.drain(0..drain);
        }
        self.mark_dirty();
    }
}
