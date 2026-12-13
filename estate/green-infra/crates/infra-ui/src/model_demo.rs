//! Interactive Full-Feature Demo Director, context menu state, and camera pivot commands.

use crate::keymap::{CenterTab, Message, UiEffect};
use crate::model::AppState;
use crate::model_governor::pick_adjacent_urn;
use crate::services::DeployedService;
use crate::simulator::SimulationEngine;
use crate::snapshot::TargetGroup;

#[derive(Debug, Clone, PartialEq)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub target_urn: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraCommand {
    Reset,
    RotateYawDeg(i16),
}

#[derive(Debug, Clone, Default)]
pub struct DemoDirector {
    elapsed_ms: u64,
    stage: u8,
    drift_injected: bool,
    fault_injected: bool,
}

impl DemoDirector {
    pub fn reset(&mut self) {
        self.elapsed_ms = 0;
        self.stage = 0;
        self.drift_injected = false;
        self.fault_injected = false;
    }

    pub fn chapter(&self) -> u8 {
        self.stage
    }

    pub fn step(&mut self, dt_ms: u64, state: &mut DemoStepCtx<'_>) {
        self.elapsed_ms = self.elapsed_ms.saturating_add(dt_ms);
        let (conv, total) = state.sim.summary_converged();
        match self.stage {
            0 if total > 0 && conv == total => {
                self.stage = 1;
                self.elapsed_ms = 0;
                *state.banner = Some(
                    "DEMO [2/4]: Converged 26-node mesh — live Satisfactory conveyor traffic flowing"
                        .into(),
                );
            }
            1 if self.elapsed_ms >= 3_200 => {
                self.stage = 2;
                self.elapsed_ms = 0;
                if !self.drift_injected {
                    self.drift_injected = true;
                    state.sim.inject_drift("gcp.vpc/green-infra-vpc");
                }
                *state.banner = Some(
                    "DEMO [3/4]: Merkle-DAG drift cascade on green-infra-vpc → deterministic auto-heal"
                        .into(),
                );
            }
            2 if conv == total && self.elapsed_ms >= 2_500 => {
                self.stage = 3;
                self.elapsed_ms = 0;
                if !self.fault_injected {
                    self.fault_injected = true;
                    state.sim.inject_fault_and_zombie("gcp.vm/node-ctrl");
                }
                *state.banner = Some(
                    "DEMO [4/4]: Zombie fault on node-ctrl → generation-fenced InspectByIdempotencyKey recovery"
                        .into(),
                );
            }
            3 if conv == total && self.elapsed_ms >= 2_500 => {
                self.stage = 4;
                *state.banner = Some(
                    "DEMO READY: Right-drag to pivot 360° · Right-click for Drift/Fault or Return to My Environment"
                        .into(),
                );
            }
            _ => {}
        }
    }
}

pub struct DemoStepCtx<'a> {
    pub sim: &'a mut SimulationEngine,
    pub banner: &'a mut Option<String>,
}

impl AppState {
    pub(crate) fn start_feature_demo(&mut self) -> UiEffect {
        match SimulationEngine::new(&self.base_project_id) {
            Ok(mut eng) => {
                eng.ambient_traffic = true;
                self.snapshot = eng.to_snapshot();
                self.sim = Some(eng);
                self.active_scene = None;
                self.active_service = DeployedService::All;
                self.active_group = TargetGroup::All;
                self.active_tab = CenterTab::Graph;
                self.demo_mode = true;
                self.animations_enabled = false;
                self.apps.active_tab = None;
                self.context_menu = None;
                self.confirm = None;
                self.demo_director.reset();
                self.status_banner = Some(
                    "DEMO [1/4]: Converging 26-node pure-IPv6 topology (max_concurrency=4)..."
                        .into(),
                );
                self.bump_topology_rev();
                self.sync_app_tabs();
                UiEffect::None
            }
            Err(e) => {
                self.status_banner = Some(e);
                UiEffect::None
            }
        }
    }

    pub(crate) fn exit_demo(&mut self) -> UiEffect {
        self.demo_mode = false;
        self.demo_director.reset();
        self.sim = None;
        self.active_scene = None;
        self.apps.active_tab = None;
        self.context_menu = None;
        self.confirm = None;
        self.status_banner = None;
        self.bump_topology_rev();
        self.sync_app_tabs();
        self.busy_label = Some("Loading local environment...".into());
        UiEffect::RefreshSnapshot
    }

    pub(crate) fn issue_camera_cmd(&mut self, cmd: CameraCommand) {
        self.camera_cmd = Some(cmd);
        self.camera_cmd_rev = self.camera_cmd_rev.wrapping_add(1);
    }

    pub(crate) fn open_context_menu(
        &mut self,
        x: f32,
        y: f32,
        target_urn: Option<String>,
    ) -> UiEffect {
        if let Some(urn) = &target_urn {
            self.selected_urn = urn.clone();
        }
        self.context_menu = Some(ContextMenuState { x, y, target_urn });
        UiEffect::None
    }

    pub(crate) fn toggle_sim_mode(&mut self) -> UiEffect {
        if self.sim.is_some() {
            self.sim = None;
            self.demo_mode = false;
            self.bump_topology_rev();
            self.sync_app_tabs();
            self.busy_label = Some("Loading local substrate...".into());
            UiEffect::RefreshSnapshot
        } else {
            match SimulationEngine::new(&self.base_project_id) {
                Ok(eng) => {
                    self.snapshot = eng.to_snapshot();
                    self.sim = Some(eng);
                    self.active_tab = CenterTab::Graph;
                    self.apps.active_tab = None;
                    self.status_banner = None;
                    self.bump_topology_rev();
                    self.sync_app_tabs();
                }
                Err(e) => self.status_banner = Some(e),
            }
            UiEffect::None
        }
    }

    pub(crate) fn move_selection(&mut self, delta: isize) -> UiEffect {
        if let Some(next_urn) =
            pick_adjacent_urn(&self.visible_targets(), &self.selected_urn, delta)
        {
            self.selected_urn = next_urn;
            self.confirm = None;
            if self.active_tab == CenterTab::Manifest {
                return UiEffect::LoadRunbook(self.selected_urn.clone());
            }
        }
        UiEffect::None
    }

    pub(crate) fn handle_escape(&mut self) -> UiEffect {
        if self.context_menu.take().is_some() {
            UiEffect::None
        } else if self.palette_open {
            self.palette_open = false;
            self.palette_query.clear();
            UiEffect::None
        } else if self.confirm.is_some() {
            self.confirm = None;
            UiEffect::None
        } else if self.apps.active_tab.take().is_some() {
            UiEffect::None
        } else if self.active_service != DeployedService::All {
            self.active_service = DeployedService::All;
            self.bump_topology_rev();
            UiEffect::None
        } else if self.active_group != TargetGroup::All {
            self.active_group = TargetGroup::All;
            self.bump_topology_rev();
            UiEffect::None
        } else {
            UiEffect::ExitApp
        }
    }
}

pub(crate) fn apply_demo_step(state: &mut AppState, dt_ms: u64) {
    if state.demo_mode
        && let Some(sim) = state.sim.as_mut()
    {
        let mut ctx = DemoStepCtx {
            sim,
            banner: &mut state.status_banner,
        };
        state.demo_director.step(dt_ms, &mut ctx);
    }
}

pub(crate) fn context_target_name(state: &AppState, override_urn: Option<&str>) -> String {
    let urn = override_urn.unwrap_or(state.selected_urn.as_str());
    state
        .snapshot
        .targets
        .iter()
        .find(|t| t.urn == urn)
        .map(|t| t.display_name.clone())
        .unwrap_or_else(|| urn.to_owned())
}

pub(crate) fn wrap_msg_close_menu(state: &mut AppState, msg: &Message) {
    if !matches!(
        msg,
        Message::OpenContextMenu { .. }
            | Message::Tick(_)
            | Message::HostPressureSampled(_)
            | Message::FabricLoaded(_)
            | Message::ServiceApiProbed(..)
    ) {
        state.context_menu = None;
    }
}
