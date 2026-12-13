//! `FrameCollisionPolicy` enforcing epoch `e` unmodeled abstention and epoch `e+1` grounding
//! ONLY after BOTH authorized frame amendment AND authorized observation of the distinguishing variable.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use leonardo_verify::z3_adapter::SmtVal;
use serde::{Deserialize, Serialize};

use super::bitemporal_adapter::AsOfEvidencePacket;
use crate::cir::{DomainVarSpec, SpecFrameDescriptor};

/// Authorized frame amendment promoting an epoch `e` frame to epoch `e+1` with a new variable.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FrameAmendment {
    pub from_frame_digest: String,
    pub from_epoch: u64,
    pub to_frame_digest: String,
    pub to_epoch: u64,
    pub added_var: DomainVarSpec,
    pub authority_key: String,
}

impl FrameAmendment {
    pub fn build(
        from_frame: &SpecFrameDescriptor,
        to_frame: &SpecFrameDescriptor,
        added_var: DomainVarSpec,
        authority_key: impl Into<String>,
    ) -> Self {
        Self {
            from_frame_digest: from_frame.digest_hex(),
            from_epoch: from_frame.epoch,
            to_frame_digest: to_frame.digest_hex(),
            to_epoch: to_frame.epoch,
            added_var,
            authority_key: authority_key.into(),
        }
    }
}

/// Decision emitted by `FrameCollisionPolicy` across epoch `e` -> `e+1`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum FrameCollisionDecision {
    AbstainUnmodeled { var: String, epoch: u64, reason: String },
    AbstainUnauthorizedAmendment { authority_key: String, reason: String },
    AbstainMissingObservation { var: String, epoch: u64, reason: String },
    Grounded { epoch: u64, frame_digest: String, distinguishing_var: String, value: SmtVal },
}

/// Enforces epoch `e` unmodeled abstention and epoch `e+1` grounding ONLY after BOTH
/// an authorized frame amendment AND an authorized live observation of the distinguishing variable.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FrameCollisionPolicy {
    pub distinguishing_var: String,
    pub required_amendment_authorities: BTreeSet<String>,
}

impl FrameCollisionPolicy {
    pub fn new<I, S>(distinguishing_var: impl Into<String>, authorities: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            distinguishing_var: distinguishing_var.into(),
            required_amendment_authorities: authorities.into_iter().map(Into::into).collect(),
        }
    }

    pub fn evaluate(
        &self,
        current_frame: &SpecFrameDescriptor,
        packet: &AsOfEvidencePacket,
        amendment: Option<&FrameAmendment>,
    ) -> FrameCollisionDecision {
        let Some(var_spec) = current_frame.var(&self.distinguishing_var) else {
            return FrameCollisionDecision::AbstainUnmodeled {
                var: self.distinguishing_var.clone(),
                epoch: current_frame.epoch,
                reason: format!(
                    "distinguishing variable '{}' is unmodeled in frame '{}' epoch {}",
                    self.distinguishing_var, current_frame.frame_id, current_frame.epoch
                ),
            };
        };

        let Some(am) = amendment else {
            return FrameCollisionDecision::AbstainUnauthorizedAmendment {
                authority_key: String::new(),
                reason: "missing FrameAmendment record for epoch transition".into(),
            };
        };
        if !self.required_amendment_authorities.contains(&am.authority_key) {
            return FrameCollisionDecision::AbstainUnauthorizedAmendment {
                authority_key: am.authority_key.clone(),
                reason: format!("authority '{}' is not authorized to amend frame", am.authority_key),
            };
        }
        let cur_digest = current_frame.digest_hex();
        if am.to_epoch != am.from_epoch.saturating_add(1)
            || am.to_epoch != current_frame.epoch
            || am.to_frame_digest != cur_digest
            || am.added_var != *var_spec
        {
            return FrameCollisionDecision::AbstainUnauthorizedAmendment {
                authority_key: am.authority_key.clone(),
                reason: "FrameAmendment digest, epoch step, or variable declaration mismatch".into(),
            };
        }

        if packet.frame_digest != cur_digest || packet.frame_epoch != current_frame.epoch {
            return FrameCollisionDecision::AbstainMissingObservation {
                var: self.distinguishing_var.clone(),
                epoch: current_frame.epoch,
                reason: "AsOfEvidencePacket is bound to a stale or mismatched frame".into(),
            };
        }
        let has_live_id = packet
            .live_assertion_ids
            .get(&self.distinguishing_var)
            .is_some_and(|ids| !ids.is_empty());
        let Some(val) = packet.values.get(&self.distinguishing_var) else {
            return FrameCollisionDecision::AbstainMissingObservation {
                var: self.distinguishing_var.clone(),
                epoch: current_frame.epoch,
                reason: format!(
                    "distinguishing variable '{}' amended in epoch {} but unobserved",
                    self.distinguishing_var, current_frame.epoch
                ),
            };
        };
        if !has_live_id || !var_spec.validate_smt_val(val) {
            return FrameCollisionDecision::AbstainMissingObservation {
                var: self.distinguishing_var.clone(),
                epoch: current_frame.epoch,
                reason: "distinguishing variable observation lacks live grounded support or violates bounds".into(),
            };
        }

        FrameCollisionDecision::Grounded {
            epoch: current_frame.epoch,
            frame_digest: cur_digest,
            distinguishing_var: self.distinguishing_var.clone(),
            value: val.clone(),
        }
    }
}
