#![forbid(unsafe_code)]

pub mod app_tabs;
pub mod backend;
pub mod graph_shapes;
pub mod keymap;
pub mod local_backend;
mod local_backend_helpers;
pub mod mock_backend;
pub mod model;
pub mod model_demo;
pub mod model_governor;
pub(crate) mod model_scene;
pub mod palette;
#[cfg(feature = "quic-remote")]
pub mod quic_backend;
pub mod scene_adapter;
pub mod services;
pub mod sim_live;
#[cfg(feature = "sim-live")]
mod sim_live_servers;
pub mod sim_types;
pub mod simulator;
pub mod snapshot;
pub mod tokens;
pub mod ui_forwarder;
pub mod view;
pub mod view_app_ui;
pub(crate) mod view_app_ui_ops;
pub mod view_chrome;
pub mod view_context_menu;
pub mod view_dashboard;
mod view_dashboard_kpi;
pub mod view_fabric;
pub mod view_graph;
pub mod view_graph_2d;
pub(crate) mod view_graph_anim;
pub(crate) mod view_graph_cache;
pub(crate) mod view_graph_conduits;
pub mod view_graph_hit;
pub mod view_graph_iso;
pub(crate) mod view_graph_iso_draw;
pub mod view_graph_overlays;
pub mod view_inspector;
pub mod view_palette;
pub mod view_sidebar;
pub mod view_tabs;
pub mod view_telemetry;
pub mod widget_ids;
