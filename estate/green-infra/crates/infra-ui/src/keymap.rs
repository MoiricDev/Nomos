use crate::model::AppState;
use crate::services::DeployedService;
use crate::sim_live::LiveProbeReport;
use crate::snapshot::{ClusterSnapshot, TargetGroup};
use fabric_telemetry::{FabricBlame, FabricBundle};
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::markdown;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CenterTab {
    #[default]
    Graph,
    Overview,
    Manifest,
    Logs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmAction {
    ReconcileTarget(String),
}

pub struct LoadedRunbook {
    pub key: String,
    pub raw: String,
    pub items: Vec<markdown::Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEffect {
    None,
    FocusPaletteInput,
    RunDiff(String),
    RunReconcile(String),
    LoadRunbook(String),
    LoadRunbookAndFabricHistory(String),
    OpenRunbookUri(String),
    RunLiveProbe,
    RefreshSnapshot,
    FetchFabric,
    FetchFabricHistory,
    FetchFabricWithHistory,
    FetchFabricBlame(String),
    ForwardServiceProbe {
        service: DeployedService,
        timeout_ms: u64,
    },
    OpenExternalUrl(String),
    ExitApp,
}

#[derive(Debug, Clone)]
pub enum Message {
    KeyPressed(Key, Modifiers),
    WindowFocused(bool),
    HostPressureSampled(crate::model_governor::HostPressureSample),
    Tick(u64),
    SnapshotLoaded(Result<ClusterSnapshot, String>),
    RunbookLoaded(String, String),
    RunbookLinkClicked(String),
    ActionCompleted(Result<ClusterSnapshot, String>),
    SelectUrn(String),
    SelectGroup(TargetGroup),
    SelectService(DeployedService),
    OpenServiceDashboard(DeployedService),
    SelectTab(CenterTab),
    SwitchEnvironment(crate::app_tabs::EnvironmentKind),
    OpenAppTab(DeployedService),
    CloseAppTab(DeployedService),
    FocusCockpit,
    ToggleAssetsSection,
    ProbeServiceApi(DeployedService, bool),
    ServiceApiProbed(DeployedService, crate::app_tabs::ServiceProbeResult),
    ServiceAction(crate::app_tabs::ServiceAction),
    OpenExternalUrl(String),
    ToggleInspector,
    ToggleTheme,
    ToggleProjection,
    ToggleSimMode,
    ToggleAnimations,
    StartFeatureDemo,
    ExitDemo,
    OpenContextMenu {
        x: f32,
        y: f32,
        target_urn: Option<String>,
    },
    CloseContextMenu,
    CameraReset,
    CameraNudgeYaw(i16),
    SimTogglePlay,
    SimStep,
    SimInjectDrift,
    SimInjectFault,
    SimRunLiveProbe,
    SimLiveProbeCompleted(Result<LiveProbeReport, String>),
    SimReset,
    TogglePalette,
    PaletteQueryChanged(String),
    PaletteMove(isize),
    PaletteExecuteSelected,
    PaletteExecuteIndex(usize),
    RequestReconcile,
    ConfirmExecute,
    CancelConfirm,
    TriggerDiff,
    Refresh,
    MoveSelection(isize),
    EscapePressed,
    SwitchScene(Option<String>),
    ExportDsl,
    RefreshFabric,
    FabricLoaded(Box<FabricBundle>),
    FabricHistoryLoaded(Result<Vec<(u64, f64)>, String>),
    SelectBlameResource(String),
    FabricBlameLoaded(String, Result<FabricBlame, String>),
}

/// Pure keyboard router: maps key presses deterministically given current modal state.
pub fn map_key_event(state: &AppState, key: Key, modifiers: Modifiers) -> Option<Message> {
    if modifiers.control() {
        return match key.as_ref() {
            Key::Character("k" | "K" | "p" | "P") => Some(Message::TogglePalette),
            Key::Character("i" | "I") => Some(Message::ToggleInspector),
            _ => None,
        };
    }
    if state.palette_open {
        return match key {
            Key::Named(Named::Escape) => Some(Message::EscapePressed),
            Key::Named(Named::ArrowDown) => Some(Message::PaletteMove(1)),
            Key::Named(Named::ArrowUp) => Some(Message::PaletteMove(-1)),
            Key::Named(Named::Enter) => Some(Message::PaletteExecuteSelected),
            _ => None,
        };
    }
    match key.as_ref() {
        Key::Named(Named::Escape) => Some(Message::EscapePressed),
        Key::Named(Named::ArrowDown) | Key::Character("j") => Some(Message::MoveSelection(1)),
        Key::Named(Named::ArrowUp) | Key::Character("k") => Some(Message::MoveSelection(-1)),
        Key::Named(Named::Space) => Some(if state.sim.is_some() {
            Message::SimTogglePlay
        } else {
            Message::ToggleAnimations
        }),
        Key::Named(Named::Enter) => Some(if state.confirm.is_some() {
            Message::ConfirmExecute
        } else {
            Message::RequestReconcile
        }),
        Key::Character("/") => Some(Message::TogglePalette),
        Key::Character("t") => Some(Message::ToggleTheme),
        Key::Character("v") => Some(Message::ToggleProjection),
        Key::Character("q") => Some(Message::CameraNudgeYaw(-45)),
        Key::Character("e") => Some(Message::CameraNudgeYaw(45)),
        Key::Character("r") => Some(Message::CameraReset),
        Key::Character("1") => Some(Message::SelectTab(CenterTab::Graph)),
        Key::Character("2") => Some(Message::SelectTab(CenterTab::Overview)),
        Key::Character("3") => Some(Message::SelectTab(CenterTab::Manifest)),
        Key::Character("4") => Some(Message::SelectTab(CenterTab::Logs)),
        _ => None,
    }
}
