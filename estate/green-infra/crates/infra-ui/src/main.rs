#![forbid(unsafe_code)]

#[cfg(feature = "agent")]
mod agent_bridge;
mod cli;
mod runtime_gov;

use cli::{UiConfig, empty_placeholder, parse_cli, window_title};
use fabric_telemetry::FabricClient;
use iced::widget::operation;
use iced::{Element, Size, Subscription, Task, Theme, keyboard, time};
use infra_ui::backend::{AnyBackend, InfraBackend};
use infra_ui::local_backend::LocalSubstrateBackend;
#[cfg(feature = "agent")]
use infra_ui::mock_backend::MockBackend;
use infra_ui::mock_backend::{edge_cases_snapshot, mock_runbook_markdown};
use infra_ui::model::{AppState, CenterTab, Message, UiEffect};
use infra_ui::services::DeployedService;
use infra_ui::sim_live::SimLiveHarness;
use infra_ui::tokens::{FONT_UI, MaterialTokens};
use infra_ui::ui_forwarder::{forward_service_probe, mock_probe_result, open_external_url};
use infra_ui::view::view_workspace;
use infra_ui::view_palette::PALETTE_INPUT_ID;
use runtime_gov::{
    build_backend, handle_keyboard_event, host_pressure_subscription, mock_blame_for,
    spawn_fabric_collect, spawn_fabric_history, spawn_runbook, window_focus_subscription,
};
use std::sync::Arc;
use std::time::Duration;

struct CockpitApp {
    state: AppState,
    local_notes: LocalSubstrateBackend,
    backend: Arc<AnyBackend>,
    live_harness: Arc<SimLiveHarness>,
    fabric_client: Arc<FabricClient>,
    mock_mode: bool,
    fabric_in_flight: bool,
}

impl CockpitApp {
    fn boot(cfg: UiConfig) -> (Self, Task<Message>) {
        let local_notes = LocalSubstrateBackend::new(cfg.project.clone(), cfg.wal_path.clone());
        let backend = build_backend(
            &cfg.project,
            cfg.mock,
            cfg.endpoint.as_deref(),
            &local_notes,
        );
        let live_harness = Arc::new(SimLiveHarness::default());
        let fabric_client = Arc::new(FabricClient::detect(cfg.fabric_data_dir.clone()));

        if cfg.mock {
            return (
                Self::new_mock(
                    &cfg.project,
                    local_notes,
                    backend,
                    live_harness,
                    fabric_client,
                ),
                Task::none(),
            );
        }

        let want_fast = !cfg.fabric && cfg.scene.as_deref() != Some("live-host");
        let initial_fabric_task =
            spawn_fabric_collect(Arc::clone(&fabric_client), cfg.fabric, want_fast);

        if cfg.fabric {
            let mut state = AppState::from_snapshot(empty_placeholder(&cfg.project));
            state.fabric_history_loaded = true;
            let _ = state.apply_message(Message::SwitchScene(Some("live-host".into())));
            return (
                Self::new_live(
                    state,
                    local_notes,
                    backend,
                    live_harness,
                    fabric_client,
                    true,
                ),
                initial_fabric_task,
            );
        }

        if let Some(scene_name) = cfg.scene {
            let mut state = AppState::from_snapshot(empty_placeholder(&cfg.project));
            let is_live_host = scene_name == "live-host";
            if is_live_host {
                state.fabric_history_loaded = true;
            }
            let _ = state.apply_message(Message::SwitchScene(Some(scene_name)));
            let task = if is_live_host {
                spawn_fabric_collect(Arc::clone(&fabric_client), true, false)
            } else {
                initial_fabric_task
            };
            return (
                Self::new_live(
                    state,
                    local_notes,
                    backend,
                    live_harness,
                    fabric_client,
                    true,
                ),
                task,
            );
        }

        if cfg.simulate {
            match AppState::new_simulated(&cfg.project) {
                Ok(state) => {
                    let initial_urn = state.selected_urn.clone();
                    let b = Arc::clone(&backend);
                    let load_rb = Task::perform(
                        async move { (initial_urn.clone(), b.load_runbook(initial_urn).await) },
                        |(u, body)| Message::RunbookLoaded(u, body),
                    );
                    return (
                        Self::new_live(
                            state,
                            local_notes,
                            backend,
                            live_harness,
                            fabric_client,
                            true,
                        ),
                        Task::batch([load_rb, initial_fabric_task]),
                    );
                }
                Err(err) => {
                    let mut state = AppState::from_snapshot(empty_placeholder(&cfg.project));
                    state.status_banner = Some(err);
                    return (
                        Self::new_live(
                            state,
                            local_notes,
                            backend,
                            live_harness,
                            fabric_client,
                            true,
                        ),
                        initial_fabric_task,
                    );
                }
            }
        }

        let state = AppState::from_snapshot(empty_placeholder(&cfg.project));
        let b = Arc::clone(&backend);
        let load = Task::perform(
            async move { b.fetch_snapshot().await },
            Message::SnapshotLoaded,
        );
        (
            Self::new_live(
                state,
                local_notes,
                backend,
                live_harness,
                fabric_client,
                true,
            ),
            Task::batch([load, initial_fabric_task]),
        )
    }

    fn new_live(
        state: AppState,
        local_notes: LocalSubstrateBackend,
        backend: Arc<AnyBackend>,
        live_harness: Arc<SimLiveHarness>,
        fabric_client: Arc<FabricClient>,
        fabric_in_flight: bool,
    ) -> Self {
        Self {
            state,
            local_notes,
            backend,
            live_harness,
            fabric_client,
            mock_mode: false,
            fabric_in_flight,
        }
    }

    fn new_mock(
        project: &str,
        local_notes: LocalSubstrateBackend,
        backend: Arc<AnyBackend>,
        live_harness: Arc<SimLiveHarness>,
        fabric_client: Arc<FabricClient>,
    ) -> Self {
        let mut state = AppState::from_snapshot(edge_cases_snapshot(project));
        let mock_bundle = fabric_telemetry::mock_fabric_bundle();
        state.ui_gov.on_fabric_bundle(&mock_bundle);
        state.fabric = Some(mock_bundle);
        state.fabric_history_loaded = true;
        let urn = state.selected_urn.clone();
        let _ = state.apply_message(Message::RunbookLoaded(
            urn.clone(),
            mock_runbook_markdown(&urn),
        ));
        Self {
            state,
            local_notes,
            backend,
            live_harness,
            fabric_client,
            mock_mode: true,
            fabric_in_flight: false,
        }
    }

    #[cfg(feature = "agent")]
    fn mock_fixture(project: &str) -> Self {
        let local_notes = LocalSubstrateBackend::new(project, None);
        let backend = Arc::new(AnyBackend::Mock(MockBackend::new(project)));
        let fc = Arc::new(FabricClient::detect(None));
        Self::new_mock(
            project,
            local_notes,
            backend,
            Arc::new(SimLiveHarness::default()),
            fc,
        )
    }

    #[cfg(feature = "agent")]
    fn simulate_fixture(project: &str) -> Result<Self, String> {
        let state = AppState::new_simulated(project)?;
        let local_notes = LocalSubstrateBackend::new(project, None);
        let backend = Arc::new(AnyBackend::Local(local_notes.clone()));
        let fc = Arc::new(FabricClient::detect(None));
        Ok(Self::new_live(
            state,
            local_notes,
            backend,
            Arc::new(SimLiveHarness::default()),
            fc,
            false,
        ))
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        if matches!(msg, Message::FabricLoaded(_)) {
            self.fabric_in_flight = false;
        }
        match self.state.apply_message(msg) {
            UiEffect::None => Task::none(),
            UiEffect::FocusPaletteInput => operation::focus(PALETTE_INPUT_ID),
            UiEffect::RunDiff(urn) => {
                let b = Arc::clone(&self.backend);
                Task::perform(
                    async move { b.run_diff(urn).await },
                    Message::ActionCompleted,
                )
            }
            UiEffect::RunReconcile(urn) => {
                let b = Arc::clone(&self.backend);
                Task::perform(
                    async move { b.run_reconcile(urn).await },
                    Message::ActionCompleted,
                )
            }
            UiEffect::LoadRunbook(urn) => spawn_runbook(Arc::clone(&self.backend), urn),
            UiEffect::LoadRunbookAndFabricHistory(urn) => {
                let rb = spawn_runbook(Arc::clone(&self.backend), urn);
                if self.mock_mode {
                    return rb;
                }
                Task::batch([rb, spawn_fabric_history(Arc::clone(&self.fabric_client))])
            }
            UiEffect::OpenRunbookUri(uri) => {
                let notes = self.local_notes.clone();
                Task::perform(
                    async move {
                        match notes.load_runbook_uri(&uri).await {
                            Ok(body) => (uri, body),
                            Err(err) => (uri, format!("## Runbook Navigation Notice\n\n{err}")),
                        }
                    },
                    |(u, body)| Message::RunbookLoaded(u, body),
                )
            }
            UiEffect::RunLiveProbe => {
                let h = Arc::clone(&self.live_harness);
                Task::perform(
                    async move { h.run_live_proof().await },
                    Message::SimLiveProbeCompleted,
                )
            }
            UiEffect::RefreshSnapshot => {
                let b = Arc::clone(&self.backend);
                Task::perform(
                    async move { b.fetch_snapshot().await },
                    Message::SnapshotLoaded,
                )
            }
            UiEffect::FetchFabric => {
                if self.mock_mode || self.fabric_in_flight {
                    return Task::none();
                }
                self.fabric_in_flight = true;
                let fast = self.state.fabric.is_some() || self.state.ui_gov.shed_optional_probes();
                spawn_fabric_collect(Arc::clone(&self.fabric_client), false, fast)
            }
            UiEffect::FetchFabricHistory => {
                if self.mock_mode {
                    return Task::none();
                }
                spawn_fabric_history(Arc::clone(&self.fabric_client))
            }
            UiEffect::FetchFabricWithHistory => {
                if self.mock_mode || self.fabric_in_flight {
                    return Task::none();
                }
                self.fabric_in_flight = true;
                spawn_fabric_collect(Arc::clone(&self.fabric_client), true, false)
            }
            UiEffect::FetchFabricBlame(resource) => {
                if self.mock_mode {
                    let blame = mock_blame_for(&resource);
                    return Task::done(Message::FabricBlameLoaded(resource, Ok(blame)));
                }
                let fc = Arc::clone(&self.fabric_client);
                Task::perform(
                    async move { (resource.clone(), fc.collect_blame(&resource).await) },
                    |(r, res)| Message::FabricBlameLoaded(r, res),
                )
            }
            UiEffect::ForwardServiceProbe {
                service,
                timeout_ms,
            } => {
                let route = self.state.apps.forwarder.route_for(service).clone();
                if self.mock_mode {
                    let res = mock_probe_result(&route);
                    return Task::done(Message::ServiceApiProbed(service, res));
                }
                Task::perform(
                    async move { (service, forward_service_probe(route, timeout_ms).await) },
                    |(s, res)| Message::ServiceApiProbed(s, res),
                )
            }
            UiEffect::OpenExternalUrl(url) => {
                open_external_url(&url);
                Task::none()
            }
            UiEffect::ExitApp => iced::exit(),
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let tokens = MaterialTokens::static_for_mode(self.state.theme_mode);
        view_workspace(&self.state, tokens)
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            keyboard::listen().filter_map(handle_keyboard_event),
            window_focus_subscription(),
        ];
        if self.state.ui_gov.window_focused && !self.mock_mode {
            subs.push(host_pressure_subscription());
        }
        if let Some(frame_ms) = self.state.animation_interval_ms() {
            subs.push(
                time::every(Duration::from_millis(frame_ms))
                    .with(frame_ms)
                    .map(|(ms, _)| Message::Tick(ms)),
            );
        }
        let on_live_host = self
            .state
            .active_scene
            .as_ref()
            .is_some_and(|(s, _)| s == "live-host");
        let on_fabric_dash = self.state.active_tab == CenterTab::Overview
            && self.state.active_service == DeployedService::FabricO11y;
        let on_logs = self.state.active_tab == CenterTab::Logs;
        if (on_live_host || on_fabric_dash || on_logs) && !self.mock_mode {
            let poll_ms = self.state.fabric_poll_interval_ms();
            subs.push(time::every(Duration::from_millis(poll_ms)).map(|_| Message::RefreshFabric));
        }
        Subscription::batch(subs)
    }

    fn theme(&self) -> Theme {
        MaterialTokens::for_mode(self.state.theme_mode).iced_theme(self.state.theme_mode)
    }
}

fn main() -> iced::Result {
    let cfg = parse_cli();
    #[cfg(feature = "agent")]
    assert!(
        cfg.mock || cfg.simulate || cfg.fabric || cfg.scene.is_some() || cfg.allow_live_mutations,
        "Refusing to run --features agent against live infrastructure without --mock, --simulate, --fabric, --scene, or --allow-live-mutations"
    );

    let title = window_title(&cfg);
    let cfg_cell = std::cell::RefCell::new(Some(cfg));
    let app = iced::application(
        move || {
            let c = cfg_cell.borrow_mut().take().unwrap_or_default();
            CockpitApp::boot(c)
        },
        CockpitApp::update,
        CockpitApp::view,
    )
    .title(move |_: &CockpitApp| title.clone())
    .theme(CockpitApp::theme)
    .subscription(CockpitApp::subscription)
    .default_font(FONT_UI)
    .window(iced::window::Settings {
        size: Size::new(1340.0, 840.0),
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: "green-infra-cockpit".into(),
            ..Default::default()
        },
        ..Default::default()
    });

    #[cfg(feature = "agent")]
    return agent_bridge::attach_and_run(app);

    #[cfg(not(feature = "agent"))]
    app.run()
}
