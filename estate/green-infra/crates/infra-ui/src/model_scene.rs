//! Scene switching, typed Rust DSL export, and live `FabricO11y` state synchronization.

use crate::keymap::{CenterTab, LoadedRunbook, Message, UiEffect};
use crate::model::AppState;
use crate::palette::PaletteAction;
use crate::scene_adapter::{GraphProjection, diagram_to_snapshot, snapshot_to_diagram};
use crate::services::DeployedService;
use crate::snapshot::TargetGroup;
use crate::tokens::ThemeMode;
use fabric_telemetry::{FabricBlame, FabricBundle, fabric_to_diagram_themed, mock_fabric_bundle};
use iced::widget::markdown;
use iso_diagram::catalog;
use iso_diagram::dsl::emit_rust_dsl;
use iso_diagram::model::ThemePreset;

fn theme_preset(mode: ThemeMode) -> ThemePreset {
    match mode {
        ThemeMode::WarmPaper => ThemePreset::WarmPaper,
        ThemeMode::ObsidianSlate => ThemePreset::ObsidianSlate,
    }
}

impl AppState {
    pub(crate) fn sync_live_host_theme(&mut self) {
        if self
            .active_scene
            .as_ref()
            .is_some_and(|(s, _)| s == "live-host")
        {
            let bundle = self.fabric.clone().unwrap_or_else(mock_fabric_bundle);
            let diag = fabric_to_diagram_themed(&bundle, theme_preset(self.theme_mode));
            self.active_scene = Some(("live-host".into(), diag));
            self.bump_topology_rev();
        }
    }

    pub(crate) fn switch_scene(&mut self, scene_opt: Option<String>) -> UiEffect {
        match scene_opt {
            Some(name) if name == "live-host" => {
                let need_fetch = self.fabric.is_none();
                let need_history = !self.fabric_history_loaded;
                let bundle = self.fabric.clone().unwrap_or_else(mock_fabric_bundle);
                let diag = fabric_to_diagram_themed(&bundle, theme_preset(self.theme_mode));
                self.sim = None;
                self.demo_mode = false;
                self.snapshot = diagram_to_snapshot(&diag);
                self.active_scene = Some((name, diag));
                self.active_service = DeployedService::All;
                self.active_group = TargetGroup::All;
                self.active_tab = CenterTab::Graph;
                self.projection = GraphProjection::Isometric;
                self.selected_urn = self
                    .snapshot
                    .targets
                    .first()
                    .map(|t| t.urn.clone())
                    .unwrap_or_default();
                self.status_banner = None;
                self.bump_topology_rev();
                self.sync_app_tabs();
                if need_fetch {
                    self.fabric_history_loaded = true;
                    UiEffect::FetchFabricWithHistory
                } else if need_history {
                    self.fabric_history_loaded = true;
                    UiEffect::FetchFabricHistory
                } else {
                    UiEffect::None
                }
            }
            Some(name) => {
                if let Some(diag) = catalog::by_name(&name) {
                    self.sim = None;
                    self.demo_mode = false;
                    self.snapshot = diagram_to_snapshot(&diag);
                    self.active_scene = Some((name, diag));
                    self.active_service = DeployedService::All;
                    self.active_group = TargetGroup::All;
                    self.active_tab = CenterTab::Graph;
                    self.projection = GraphProjection::Isometric;
                    self.selected_urn = self
                        .snapshot
                        .targets
                        .first()
                        .map(|t| t.urn.clone())
                        .unwrap_or_default();
                    self.status_banner = None;
                    self.bump_topology_rev();
                    self.sync_app_tabs();
                } else {
                    self.status_banner = Some(format!("Unknown iso-diagram scene `{name}`"));
                }
                UiEffect::None
            }
            None => {
                self.active_scene = None;
                self.sim = None;
                self.demo_mode = false;
                self.active_service = DeployedService::All;
                self.status_banner = None;
                self.bump_topology_rev();
                self.sync_app_tabs();
                UiEffect::RefreshSnapshot
            }
        }
    }

    pub(crate) fn select_service(
        &mut self,
        svc: DeployedService,
        open_dashboard: bool,
    ) -> UiEffect {
        self.active_service = svc;
        self.active_group = TargetGroup::All;
        self.confirm = None;
        self.bump_topology_rev();
        if open_dashboard || svc == DeployedService::All {
            self.apps.active_tab = None;
        }
        if open_dashboard {
            self.active_tab = CenterTab::Overview;
        }
        let want_history = svc == DeployedService::FabricO11y && !self.fabric_history_loaded;
        if want_history {
            self.fabric_history_loaded = true;
        }
        if let Some(urn) = svc.primary_urn(&self.snapshot.targets) {
            self.selected_urn = urn.clone();
            if want_history {
                return UiEffect::LoadRunbookAndFabricHistory(urn);
            }
            return UiEffect::LoadRunbook(urn);
        }
        if want_history {
            return UiEffect::FetchFabricHistory;
        }
        UiEffect::None
    }

    pub(crate) fn apply_fabric_bundle(&mut self, mut bundle: FabricBundle) -> UiEffect {
        // Accumulate rolling host memory samples across fast 5s polls without full Parquet rescans.
        if let Some(prev) = &self.fabric {
            bundle.metric_series = merge_metric_series(&prev.metric_series, bundle.metric_series);
        }
        if self.active_blame_resource == "memory"
            && let Some(blame) = &bundle.blame_memory
        {
            self.active_blame = Some(blame.clone());
        }
        let diag = fabric_to_diagram_themed(&bundle, theme_preset(self.theme_mode));
        self.fabric = Some(bundle);
        if self
            .active_scene
            .as_ref()
            .is_some_and(|(s, _)| s == "live-host")
        {
            let keep = diag.find_node_by_slug(&self.selected_urn).is_some();
            self.snapshot = diagram_to_snapshot(&diag);
            self.active_scene = Some(("live-host".into(), diag));
            self.bump_topology_rev();
            if !keep {
                self.selected_urn = self
                    .snapshot
                    .targets
                    .first()
                    .map(|t| t.urn.clone())
                    .unwrap_or_default();
            }
        }
        UiEffect::None
    }

    pub(crate) fn apply_fabric_history(
        &mut self,
        res: Result<Vec<(u64, f64)>, String>,
    ) -> UiEffect {
        match res {
            Ok(pts) => {
                if let Some(bundle) = &mut self.fabric {
                    bundle.metric_series = merge_metric_series(&bundle.metric_series, pts);
                }
            }
            Err(err) => {
                let msg = format!("query_mem_history: {err}");
                if let Some(bundle) = &mut self.fabric {
                    if !bundle.warnings.contains(&msg) {
                        bundle.warnings.push(msg);
                    }
                } else {
                    self.status_banner = Some(msg);
                }
            }
        }
        UiEffect::None
    }

    pub(crate) fn select_blame_resource(&mut self, resource: String) -> UiEffect {
        self.active_blame_resource = resource.clone();
        if resource == "memory" {
            self.active_blame = self.fabric.as_ref().and_then(|b| b.blame_memory.clone());
        }
        UiEffect::FetchFabricBlame(resource)
    }

    pub(crate) fn apply_fabric_blame(
        &mut self,
        resource: String,
        res: Result<FabricBlame, String>,
    ) -> UiEffect {
        match res {
            Ok(blame) => {
                if resource == "memory"
                    && let Some(bundle) = &mut self.fabric
                {
                    bundle.blame_memory = Some(blame.clone());
                }
                if resource == self.active_blame_resource {
                    self.active_blame = Some(blame);
                }
            }
            Err(err) => {
                let msg = format!("blame({resource}): {err}");
                if let Some(bundle) = &mut self.fabric {
                    if !bundle.warnings.contains(&msg) {
                        bundle.warnings.push(msg);
                    }
                } else {
                    self.status_banner = Some(msg);
                }
            }
        }
        UiEffect::None
    }

    pub(crate) fn export_active_dsl(&mut self) -> UiEffect {
        let diag = self
            .active_scene
            .as_ref()
            .map(|(_, d)| d.clone())
            .unwrap_or_else(|| {
                snapshot_to_diagram(
                    &self.snapshot.targets,
                    &self.snapshot.project_id,
                    self.theme_mode,
                )
            });
        let raw = format!(
            "## Exported Strongly Typed Rust eDSL\n\n```rust\n{}\n```\n",
            emit_rust_dsl(&diag)
        );
        let items: Vec<markdown::Item> = markdown::parse(&raw).collect();
        self.loaded_runbook = Some(LoadedRunbook {
            key: format!("dsl:{}", diag.title),
            raw,
            items,
        });
        self.active_tab = CenterTab::Manifest;
        self.status_banner =
            Some("Exported current topology as compile-time Rust iso_diagram! macro".into());
        UiEffect::None
    }

    pub(crate) fn execute_palette_at(&mut self, idx: usize) -> UiEffect {
        let entries = self.palette_entries();
        let Some(entry) = entries.get(idx) else {
            return UiEffect::None;
        };
        let action = entry.action.clone();
        self.palette_open = false;
        self.palette_query.clear();
        self.palette_cursor = 0;
        match action {
            PaletteAction::SelectTarget(urn) => self.apply_message(Message::SelectUrn(urn)),
            PaletteAction::TriggerDiff => self.apply_message(Message::TriggerDiff),
            PaletteAction::RequestReconcile => self.apply_message(Message::RequestReconcile),
            PaletteAction::ToggleInspector => self.apply_message(Message::ToggleInspector),
            PaletteAction::ToggleTheme => self.apply_message(Message::ToggleTheme),
            PaletteAction::ToggleProjection => self.apply_message(Message::ToggleProjection),
            PaletteAction::ToggleSimMode => self.apply_message(Message::ToggleSimMode),
            PaletteAction::SimTogglePlay => self.apply_message(Message::SimTogglePlay),
            PaletteAction::SimInjectDrift => self.apply_message(Message::SimInjectDrift),
            PaletteAction::SimRunLiveProbe => self.apply_message(Message::SimRunLiveProbe),
            PaletteAction::SwitchTab(tab) => self.apply_message(Message::SelectTab(tab)),
            PaletteAction::SelectService(svc) => self.apply_message(Message::SelectService(svc)),
            PaletteAction::SwitchScene(opt) => self.apply_message(Message::SwitchScene(opt)),
            PaletteAction::ExportDsl => self.apply_message(Message::ExportDsl),
            PaletteAction::RefreshFabric => self.apply_message(Message::RefreshFabric),
            PaletteAction::ClearFilter => {
                self.apply_message(Message::SelectGroup(TargetGroup::All))
            }
            PaletteAction::Refresh => self.apply_message(Message::Refresh),
        }
    }
}

fn merge_metric_series(existing: &[(u64, f64)], incoming: Vec<(u64, f64)>) -> Vec<(u64, f64)> {
    let mut merged = existing.to_vec();
    for pt in incoming {
        if !merged.iter().any(|&(ts, _)| ts == pt.0) {
            merged.push(pt);
        }
    }
    merged.sort_by_key(|&(ts, _)| ts);
    if merged.len() > 48 {
        let drop_n = merged.len() - 48;
        merged.drain(..drop_n);
    }
    merged
}
