//! Study X-44 / Leonardo v0.3 bridges: bitemporal `as-of` evidence packet adapter,
//! frame-collision epoch gating, and shadow `F-185` second-view witness diagnostics.
#![forbid(unsafe_code)]

pub mod bitemporal_adapter;
pub mod frame_collision;
pub mod shadow_f185;

pub use bitemporal_adapter::{AdapterError, AsOfEvidencePacket};
pub use frame_collision::{FrameAmendment, FrameCollisionDecision, FrameCollisionPolicy};
pub use shadow_f185::{
    ShadowDisagreementKind, ShadowF185Input, ShadowF185Record, ShadowF185Summary,
    evaluate_shadow_f185_batch, evaluate_shadow_f185_pair,
};
