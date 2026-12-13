//! `SurfaceIrProposal` container preserving explicit guard scope and frame digest binding.
#![forbid(unsafe_code)]

use leonardo_core::{
    ContentDigest,
    canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher},
};
use serde::{Deserialize, Serialize};

use super::ast::{AstStats, SurfaceExpr, SurfaceLimits};
use crate::cir::{BijectiveRename, ProposalStatus, SpecFrameDescriptor};

/// Complete typed `SurfaceIR` proposal preserving explicit guard scope and frame digest binding.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SurfaceIrProposal {
    pub status: ProposalStatus,
    pub guard: Option<SurfaceExpr>,
    pub rule: SurfaceExpr,
    pub frame_digest: Option<String>,
}

impl SurfaceIrProposal {
    pub fn ground(
        guard: Option<SurfaceExpr>,
        rule: SurfaceExpr,
        frame_digest: Option<String>,
    ) -> Self {
        Self { status: ProposalStatus::Ground, guard, rule, frame_digest }
    }

    pub fn abstain_contradiction(frame_digest: Option<String>) -> Self {
        Self {
            status: ProposalStatus::AbstainContradiction,
            guard: None,
            rule: SurfaceExpr::Const { value: false },
            frame_digest,
        }
    }

    pub fn abstain_ambiguous(frame_digest: Option<String>) -> Self {
        Self {
            status: ProposalStatus::AbstainAmbiguous,
            guard: None,
            rule: SurfaceExpr::Const { value: false },
            frame_digest,
        }
    }

    pub fn ast_stats(&self) -> AstStats {
        let r = self.rule.stats();
        if let Some(g) = &self.guard {
            let gs = g.stats();
            AstStats { depth: gs.depth.max(r.depth), nodes: gs.nodes.saturating_add(r.nodes) }
        } else {
            r
        }
    }

    pub fn validate_bounds(&self, limits: &SurfaceLimits) -> Result<(), String> {
        let stats = self.ast_stats();
        if stats.depth > limits.max_depth {
            return Err(format!("SurfaceIR AST depth {} exceeds max {}", stats.depth, limits.max_depth));
        }
        if stats.nodes > limits.max_nodes {
            return Err(format!("SurfaceIR AST node count {} exceeds max {}", stats.nodes, limits.max_nodes));
        }
        Ok(())
    }

    pub fn verify_frame_digest(&self, desc: &SpecFrameDescriptor) -> Result<(), String> {
        if let Some(expected) = &self.frame_digest {
            let actual = desc.digest_hex();
            if *expected != actual {
                return Err(format!(
                    "SurfaceIR frame_digest mismatch: proposal={expected}, descriptor={actual}"
                ));
            }
        }
        Ok(())
    }

    pub fn rename_bijectively(&self, mapping: &BijectiveRename) -> Result<Self, String> {
        Ok(Self {
            status: self.status,
            guard: self.guard.as_ref().map(|g| g.rename_bijectively(mapping)).transpose()?,
            rule: self.rule.rename_bijectively(mapping)?,
            frame_digest: Some(mapping.target_descriptor.digest_hex()),
        })
    }

    pub fn content_digest(&self) -> ContentDigest {
        let mut h = CanonicalHasher::new("leonardo.surface_ir_proposal", CANONICAL_ENCODING_VERSION);
        let s = serde_json::to_string(self).unwrap_or_default();
        h.update_str(&s);
        h.finish()
    }
}
