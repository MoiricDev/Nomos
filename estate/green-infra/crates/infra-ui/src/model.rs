use crate::app_tabs::AppTabsState;
use crate::model_demo::{
    CameraCommand, ContextMenuState, DemoDirector, apply_demo_step, wrap_msg_close_menu,
};
use crate::model_governor::{UiGovernorState, pick_default_urn};
use crate::palette::{PaletteEntry, rank_palette_entries};
use crate::scene_adapter::GraphProjection;
use crate::services::DeployedService;
use crate::simulator::SimulationEngine;
use crate::snapshot::{ClusterSnapshot, TargetGroup, TargetSnapshot, TargetStatus};
use crate::tokens::ThemeMode;
use crate::view_graph::CachedGraphLayout;
use fabric_telemetry::{FabricBlame, FabricBundle};
use iced::widget::markdown;
use iso_diagram::model::Diagram;
use std::cell::RefCell;

pub use crate::keymap::{
    CenterTab, ConfirmAction, LoadedRunbook, Message, UiEffect, map_key_event,
};

pub struct AppState {
    pub base_project_id: String,
    pub snapshot: ClusterSnapshot,
    pub selected_urn: String,
    pub active_service: DeployedService,
    pub active_group: TargetGroup,
    pub active_tab: CenterTab,
    pub theme_mode: ThemeMode,
    pub projection: GraphProjection,
    pub inspector_open: bool,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_cursor: usize,
    pub confirm: Option<ConfirmAction>,
    pub busy_label: Option<String>,
    pub status_banner: Option<String>,
    pub loaded_runbook: Option<LoadedRunbook>,
    pub sim: Option<SimulationEngine>,
    pub fabric: Option<FabricBundle>,
    pub fabric_history_loaded: bool,
    pub active_blame_resource: String,
    pub active_blame: Option<FabricBlame>,
    pub active_scene: Option<(String, Diagram)>,
    pub ui_gov: UiGovernorState,
    pub anim_phase: f32,
    pub topology_rev: u64,
    pub animations_enabled: bool,
    pub demo_mode: bool,
    pub demo_director: DemoDirector,
    pub context_menu: Option<ContextMenuState>,
    pub camera_cmd_rev: u64,
    pub camera_cmd: Option<CameraCommand>,
    pub apps: AppTabsState,
    pub assets_expanded: bool,
    pub(crate) layout_cache: RefCell<Option<CachedGraphLayout>>,
}

impl AppState {
    pub fn from_snapshot(snapshot: ClusterSnapshot) -> Self {
        let base_project_id = snapshot.project_id.clone();
        let selected_urn = pick_default_urn(&snapshot.targets);
        let apps = AppTabsState::for_targets(&snapshot.targets);
        Self {
            base_project_id,
            snapshot,
            selected_urn,
            active_service: DeployedService::All,
            active_group: TargetGroup::All,
            active_tab: CenterTab::Graph,
            theme_mode: ThemeMode::default(),
            projection: GraphProjection::default(),
            inspector_open: true,
            palette_open: false,
            palette_query: String::new(),
            palette_cursor: 0,
            confirm: None,
            busy_label: None,
            status_banner: None,
            loaded_runbook: None,
            sim: None,
            fabric: None,
            fabric_history_loaded: false,
            active_blame_resource: "memory".into(),
            active_blame: None,
            active_scene: None,
            ui_gov: UiGovernorState::default(),
            anim_phase: 0.0,
            topology_rev: 1,
            animations_enabled: false,
            demo_mode: false,
            demo_director: DemoDirector::default(),
            context_menu: None,
            camera_cmd_rev: 0,
            camera_cmd: None,
            apps,
            assets_expanded: false,
            layout_cache: RefCell::new(None),
        }
    }

    pub fn new_simulated(project_id: &str) -> Result<Self, String> {
        let sim = SimulationEngine::new(project_id)?;
        let mut state = Self::from_snapshot(sim.to_snapshot());
        state.sim = Some(sim);
        Ok(state)
    }

    pub(crate) fn bump_topology_rev(&mut self) {
        self.topology_rev = self.topology_rev.wrapping_add(1);
    }

    pub fn visible_targets(&self) -> Vec<&TargetSnapshot> {
        self.snapshot
            .targets
            .iter()
            .filter(|t| {
                self.active_service.matches_target(t)
                    && (self.active_group == TargetGroup::All || t.group == self.active_group)
            })
            .collect()
    }

    pub fn selected_target(&self) -> Option<&TargetSnapshot> {
        self.snapshot
            .targets
            .iter()
            .find(|t| t.urn == self.selected_urn)
    }

    pub fn group_count(&self, group: TargetGroup) -> usize {
        if group == TargetGroup::All {
            self.snapshot.targets.len()
        } else {
            self.snapshot
                .targets
                .iter()
                .filter(|t| t.group == group)
                .count()
        }
    }

    pub fn health_summary(&self) -> (usize, usize) {
        let total = self.snapshot.targets.len();
        let healthy = self
            .snapshot
            .targets
            .iter()
            .filter(|t| !matches!(t.status, TargetStatus::Drifted | TargetStatus::Poisoned))
            .count();
        (healthy, total)
    }

    pub fn is_animating(&self) -> bool {
        if !self.ui_gov.window_focused
            || self.active_tab != CenterTab::Graph
            || self.apps.active_tab.is_some()
            || self.ui_gov.frame_interval_ms() == 0
        {
            return false;
        }
        if let Some(sim) = &self.sim
            && !self.demo_mode
        {
            return sim.has_active_work();
        }
        self.animations_enabled
            || self
                .sim
                .as_ref()
                .is_some_and(SimulationEngine::has_active_work)
    }

    pub fn animation_interval_ms(&self) -> Option<u64> {
        self.is_animating()
            .then(|| self.ui_gov.frame_interval_ms())
            .filter(|&ms| ms > 0)
    }

    pub fn fabric_poll_interval_ms(&self) -> u64 {
        self.ui_gov.poll_interval_ms()
    }

    pub fn palette_entries(&self) -> Vec<PaletteEntry> {
        rank_palette_entries(&self.snapshot.targets, &self.palette_query)
    }

    pub fn apply_message(&mut self, msg: Message) -> UiEffect {
        wrap_msg_close_menu(self, &msg);
        match msg {
            Message::KeyPressed(key, mods) => {
                map_key_event(self, key, mods).map_or(UiEffect::None, |m| self.apply_message(m))
            }
            Message::WindowFocused(focused) => {
                self.ui_gov.on_focus_changed(focused);
                UiEffect::None
            }
            Message::HostPressureSampled(s) => {
                self.ui_gov.on_host_pressure(s);
                UiEffect::None
            }
            Message::Tick(dt_ms) => {
                self.anim_phase = (self.anim_phase + (dt_ms as f32 / 1000.0)).rem_euclid(1000.0);
                if let Some(sim) = &mut self.sim {
                    let before = sim.state_epoch();
                    sim.tick(dt_ms);
                    if sim.state_epoch() != before {
                        self.snapshot = sim.to_snapshot();
                        self.bump_topology_rev();
                    }
                }
                apply_demo_step(self, dt_ms);
                UiEffect::None
            }
            Message::SnapshotLoaded(Ok(snap)) | Message::ActionCompleted(Ok(snap)) => {
                self.apply_snapshot_ok(snap)
            }
            Message::SnapshotLoaded(Err(err)) | Message::ActionCompleted(Err(err)) => {
                self.busy_label = None;
                self.status_banner = Some(err);
                UiEffect::None
            }
            Message::RunbookLoaded(key, raw) => {
                let items: Vec<markdown::Item> = markdown::parse(&raw).collect();
                self.loaded_runbook = Some(LoadedRunbook { key, raw, items });
                UiEffect::None
            }
            Message::RunbookLinkClicked(uri) => UiEffect::OpenRunbookUri(uri),
            Message::SelectUrn(urn) => {
                self.selected_urn = urn.clone();
                self.confirm = None;
                UiEffect::LoadRunbook(urn)
            }
            Message::SelectGroup(group) => {
                if group == TargetGroup::All {
                    self.active_service = DeployedService::All;
                }
                self.active_group = group;
                self.bump_topology_rev();
                let visible = self.visible_targets();
                if !visible.iter().any(|t| t.urn == self.selected_urn)
                    && let Some(first) = visible.first()
                {
                    self.selected_urn = first.urn.clone();
                }
                UiEffect::None
            }
            Message::SelectService(svc) => self.select_service(svc, false),
            Message::OpenServiceDashboard(svc) => self.select_service(svc, true),
            Message::SelectTab(tab) => {
                self.active_tab = tab;
                self.apps.active_tab = None;
                if tab == CenterTab::Manifest && !self.selected_urn.is_empty() {
                    UiEffect::LoadRunbook(self.selected_urn.clone())
                } else {
                    UiEffect::None
                }
            }
            Message::SwitchEnvironment(env) => self.switch_environment(env),
            Message::OpenAppTab(svc) => self.open_app_tab(svc),
            Message::CloseAppTab(svc) => self.close_app_tab(svc),
            Message::FocusCockpit => {
                self.apps.active_tab = None;
                self.active_service = DeployedService::All;
                self.bump_topology_rev();
                UiEffect::None
            }
            Message::ToggleAssetsSection => {
                self.assets_expanded = !self.assets_expanded;
                UiEffect::None
            }
            Message::ProbeServiceApi(svc, force) => self.trigger_governed_forward(svc, force),
            Message::ServiceApiProbed(svc, res) => self.apply_probe_result(svc, res),
            Message::ServiceAction(act) => self.apply_service_action(act),
            Message::OpenExternalUrl(url) => UiEffect::OpenExternalUrl(url),
            Message::ToggleInspector => {
                self.inspector_open = !self.inspector_open;
                UiEffect::None
            }
            Message::ToggleTheme => {
                self.theme_mode = self.theme_mode.toggle();
                self.sync_live_host_theme();
                UiEffect::None
            }
            Message::ToggleProjection => {
                self.projection = self.projection.toggle();
                self.bump_topology_rev();
                UiEffect::None
            }
            Message::ToggleSimMode => self.toggle_sim_mode(),
            Message::ToggleAnimations => {
                self.animations_enabled = !self.animations_enabled;
                UiEffect::None
            }
            Message::StartFeatureDemo => self.start_feature_demo(),
            Message::ExitDemo => self.exit_demo(),
            Message::OpenContextMenu { x, y, target_urn } => {
                self.open_context_menu(x, y, target_urn)
            }
            Message::CloseContextMenu => {
                self.context_menu = None;
                UiEffect::None
            }
            Message::CameraReset => {
                self.issue_camera_cmd(CameraCommand::Reset);
                UiEffect::None
            }
            Message::CameraNudgeYaw(deg) => {
                self.issue_camera_cmd(CameraCommand::RotateYawDeg(deg));
                UiEffect::None
            }
            Message::SimTogglePlay => {
                if let Some(s) = &mut self.sim {
                    s.playing = !s.playing;
                }
                UiEffect::None
            }
            Message::SimStep => {
                if let Some(s) = &mut self.sim {
                    s.step_once();
                    self.snapshot = s.to_snapshot();
                    self.bump_topology_rev();
                }
                UiEffect::None
            }
            Message::SimInjectDrift => {
                if let Some(s) = &mut self.sim {
                    s.inject_drift(&self.selected_urn);
                    self.snapshot = s.to_snapshot();
                    self.bump_topology_rev();
                }
                UiEffect::None
            }
            Message::SimInjectFault => {
                if let Some(s) = &mut self.sim {
                    s.inject_fault_and_zombie(&self.selected_urn);
                    self.snapshot = s.to_snapshot();
                    self.bump_topology_rev();
                }
                UiEffect::None
            }
            Message::SimRunLiveProbe => {
                self.busy_label = Some("Running live IPv6 + bwrap probe...".into());
                UiEffect::RunLiveProbe
            }
            Message::SimLiveProbeCompleted(Ok(report)) => {
                self.busy_label = None;
                self.status_banner = Some(format!(
                    "Live IPv6 proof passed ({} ms, bwrap={}, 401={}, files.list={})",
                    report.rtt_ms, report.bwrap_ok, report.lease_401_ok, report.drive_list_calls
                ));
                if let Some(s) = &mut self.sim {
                    s.apply_live_probe_result(&report);
                    self.snapshot = s.to_snapshot();
                    self.bump_topology_rev();
                }
                UiEffect::None
            }
            Message::SimLiveProbeCompleted(Err(err)) => {
                self.busy_label = None;
                self.status_banner = Some(format!("Live probe failed: {err}"));
                UiEffect::None
            }
            Message::SimReset => {
                if let Some(s) = &mut self.sim
                    && let Err(e) = s.reset()
                {
                    self.status_banner = Some(e);
                }
                if let Some(s) = &self.sim {
                    self.snapshot = s.to_snapshot();
                    self.bump_topology_rev();
                }
                UiEffect::None
            }
            Message::TogglePalette => {
                self.palette_open = !self.palette_open;
                self.palette_query.clear();
                self.palette_cursor = 0;
                if self.palette_open {
                    UiEffect::FocusPaletteInput
                } else {
                    UiEffect::None
                }
            }
            Message::PaletteQueryChanged(q) => {
                self.palette_query = q;
                self.palette_cursor = 0;
                UiEffect::None
            }
            Message::PaletteMove(delta) => {
                let len = self.palette_entries().len();
                if len > 0 {
                    let cur = self.palette_cursor.min(len - 1) as isize;
                    self.palette_cursor = (cur + delta).rem_euclid(len as isize) as usize;
                }
                UiEffect::None
            }
            Message::PaletteExecuteSelected => self.execute_palette_at(self.palette_cursor),
            Message::PaletteExecuteIndex(idx) => self.execute_palette_at(idx),
            Message::RequestReconcile => {
                if self.sim.is_some() {
                    return self.apply_message(Message::SimReset);
                }
                if !self.selected_urn.is_empty() {
                    self.confirm = Some(ConfirmAction::ReconcileTarget(self.selected_urn.clone()));
                }
                UiEffect::None
            }
            Message::ConfirmExecute => {
                if let Some(ConfirmAction::ReconcileTarget(urn)) = self.confirm.take() {
                    self.busy_label = Some(format!("Reconciling {urn}..."));
                    return UiEffect::RunReconcile(urn);
                }
                UiEffect::None
            }
            Message::CancelConfirm => {
                self.confirm = None;
                UiEffect::None
            }
            Message::TriggerDiff => {
                self.confirm = None;
                if self.sim.is_some() {
                    return self.apply_message(Message::SimRunLiveProbe);
                }
                self.busy_label = Some(format!("Inspecting {}...", self.selected_urn));
                UiEffect::RunDiff(self.selected_urn.clone())
            }
            Message::Refresh => {
                if let Some(s) = &self.sim {
                    self.snapshot = s.to_snapshot();
                    self.bump_topology_rev();
                    return UiEffect::None;
                }
                self.busy_label = Some("Refreshing snapshot...".into());
                UiEffect::RefreshSnapshot
            }
            Message::MoveSelection(delta) => self.move_selection(delta),
            Message::EscapePressed => self.handle_escape(),
            Message::SwitchScene(scene_opt) => self.switch_scene(scene_opt),
            Message::ExportDsl => self.export_active_dsl(),
            Message::RefreshFabric => UiEffect::FetchFabric,
            Message::FabricLoaded(bundle) => {
                self.ui_gov.on_fabric_bundle(&bundle);
                self.apply_fabric_bundle(*bundle)
            }
            Message::FabricHistoryLoaded(res) => self.apply_fabric_history(res),
            Message::SelectBlameResource(res) => self.select_blame_resource(res),
            Message::FabricBlameLoaded(res, result) => self.apply_fabric_blame(res, result),
        }
    }
}
