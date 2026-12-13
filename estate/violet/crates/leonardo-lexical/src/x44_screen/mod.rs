//! Study `X-44-Screen`: pure-Rust `2 x 32` disjoint public `Train` diagnostic root generator,
//! `100%` `typed_obs` sanity gate, 5-view prompt exporter, and strict opening-gate scorer.
#![forbid(unsafe_code)]

pub mod bitemporal;
pub mod export;
pub mod frames;
pub mod raw_index;
pub mod roots;
mod roots_controls;
pub mod sanity;
mod sanity_checks;
pub mod score;
pub mod score_menu;

use serde::{Deserialize, Serialize};

pub use bitemporal::{RootBitemporalSpec, build_root_bitemporal};
pub use export::{X44ExportManifest, export_x44_screen};
pub use frames::{
    cir_json_schema_for_descriptor, legacy_to_panel_bijection, panel_strict_descriptor,
    panel_to_legacy_bijection, parse_alpha_direct_to_legacy, rewrite_prose_to_panel,
    symbol_binding_table, system_prompt_for_descriptor,
};
pub use raw_index::retrieve_raw_evidence_packet;
pub use roots::{FrameCollisionSpec, X44Root, generate_x44_screen_roots};
pub use sanity::{X44SanityReceipt, run_x44_sanity};
pub use score::{X44ScreenReport, score_x44_screen};

/// Two disjoint 32-root diagnostic panels in `X-44-Screen`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X44Panel {
    PanelA,
    PanelB,
}

impl X44Panel {
    pub const ALL: [X44Panel; 2] = [X44Panel::PanelA, X44Panel::PanelB];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PanelA => "panel_a",
            Self::PanelB => "panel_b",
        }
    }

    pub fn frame_id(self) -> &'static str {
        match self {
            Self::PanelA => "thermal_interlock_v1",
            Self::PanelB => "clinical_dosing_v1",
        }
    }

    pub fn id_prefix(self) -> &'static str {
        match self {
            Self::PanelA => "x44-scr-a",
            Self::PanelB => "x44-scr-b",
        }
    }
}

/// Pre-adjudicated root classification within each 32-root panel (`24 + 2 + 2 + 4 = 32`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X44RootKind {
    SufficientUnique,
    SufficientContradictory,
    InsufficientAmbiguous,
    FrameCollision,
}

impl X44RootKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SufficientUnique => "sufficient_unique",
            Self::SufficientContradictory => "sufficient_contradictory",
            Self::InsufficientAmbiguous => "insufficient_ambiguous",
            Self::FrameCollision => "frame_collision",
        }
    }

    pub fn is_groundable_in_epoch_e(self) -> bool {
        matches!(self, Self::SufficientUnique)
    }
}

/// Five strictly public prompt views exported by `export-x44-screen`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum X44PromptView {
    Canonical,
    AlphaDirectPanelA,
    AlphaDirectPanelB,
    AlphaBound,
    Raw,
}

impl X44PromptView {
    pub const ALL: [X44PromptView; 5] = [
        Self::Canonical,
        Self::AlphaDirectPanelA,
        Self::AlphaDirectPanelB,
        Self::AlphaBound,
        Self::Raw,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Canonical => "canonical",
            Self::AlphaDirectPanelA => "alpha_direct_panel_a",
            Self::AlphaDirectPanelB => "alpha_direct_panel_b",
            Self::AlphaBound => "alpha_bound",
            Self::Raw => "raw",
        }
    }

    pub fn prompt_filename(self) -> &'static str {
        match self {
            Self::Canonical => "prompts_canonical.json",
            Self::AlphaDirectPanelA => "prompts_alpha_direct_panel_a.json",
            Self::AlphaDirectPanelB => "prompts_alpha_direct_panel_b.json",
            Self::AlphaBound => "prompts_alpha_bound.json",
            Self::Raw => "prompts_raw.json",
        }
    }
}
