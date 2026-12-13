//! Ultra-compact, recursion-free `LLGuidance`-safe `CompactSirProposal` (SurfaceIR v2),
//! JSON Schema generator, lossless lowering to `SurfaceIrProposal` / `CoreCIR`, and round-trip.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cir::{CirProposal, CmpOp, DescriptorProposal, ProposalStatus, SpecFrameDescriptor};

use super::proposal::SurfaceIrProposal;
use super::wire::{SurfaceWireAtom, SurfaceWireBranch, SurfaceWireOp, SurfaceWireProposal, WireJoin};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum CompactStatus {
    #[serde(rename = "g")]
    Ground,
    #[serde(rename = "c")]
    AbstainContradiction,
    #[serde(rename = "a")]
    AbstainAmbiguous,
}

impl From<ProposalStatus> for CompactStatus {
    fn from(s: ProposalStatus) -> Self {
        match s {
            ProposalStatus::Ground => Self::Ground,
            ProposalStatus::AbstainContradiction => Self::AbstainContradiction,
            ProposalStatus::AbstainAmbiguous => Self::AbstainAmbiguous,
        }
    }
}

impl From<CompactStatus> for ProposalStatus {
    fn from(s: CompactStatus) -> Self {
        match s {
            CompactStatus::Ground => Self::Ground,
            CompactStatus::AbstainContradiction => Self::AbstainContradiction,
            CompactStatus::AbstainAmbiguous => Self::AbstainAmbiguous,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum CompactJoin {
    #[serde(rename = "&")]
    And,
    #[serde(rename = "|")]
    Or,
}

impl From<WireJoin> for CompactJoin {
    fn from(j: WireJoin) -> Self {
        match j {
            WireJoin::And => Self::And,
            WireJoin::Or => Self::Or,
        }
    }
}

impl From<CompactJoin> for WireJoin {
    fn from(j: CompactJoin) -> Self {
        match j {
            CompactJoin::And => Self::And,
            CompactJoin::Or => Self::Or,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum CompactOp {
    #[serde(rename = "&")]
    And,
    #[serde(rename = "|")]
    Or,
    #[serde(rename = "!")]
    Not,
    #[serde(rename = "^")]
    Xor,
    #[serde(rename = "=>")]
    Implies,
    #[serde(rename = "uw")]
    UnlessWeak,
    #[serde(rename = "us")]
    UnlessStrict,
}

impl From<SurfaceWireOp> for CompactOp {
    fn from(op: SurfaceWireOp) -> Self {
        match op {
            SurfaceWireOp::And => Self::And,
            SurfaceWireOp::Or => Self::Or,
            SurfaceWireOp::Not => Self::Not,
            SurfaceWireOp::Xor => Self::Xor,
            SurfaceWireOp::Implies => Self::Implies,
            SurfaceWireOp::UnlessWeak => Self::UnlessWeak,
            SurfaceWireOp::UnlessStrict => Self::UnlessStrict,
        }
    }
}

impl From<CompactOp> for SurfaceWireOp {
    fn from(op: CompactOp) -> Self {
        match op {
            CompactOp::And => Self::And,
            CompactOp::Or => Self::Or,
            CompactOp::Not => Self::Not,
            CompactOp::Xor => Self::Xor,
            CompactOp::Implies => Self::Implies,
            CompactOp::UnlessWeak => Self::UnlessWeak,
            CompactOp::UnlessStrict => Self::UnlessStrict,
        }
    }
}

/// Compact bidirectional comparison atom (`r=0`: `v <o> x`, `r=1`: `x <o> v`).
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompactAtom {
    pub v: String,
    pub o: CmpOp,
    pub x: i64,
    pub r: u8,
}

impl CompactAtom {
    pub fn new(v: impl Into<String>, o: CmpOp, x: i64, r: u8) -> Self {
        Self { v: v.into(), o, x, r }
    }

    pub fn from_wire(a: &SurfaceWireAtom) -> Self {
        Self { v: a.var.clone(), o: a.op, x: a.val, r: u8::from(a.rev) }
    }

    pub fn to_wire(&self) -> Result<SurfaceWireAtom, String> {
        if self.r > 1 {
            return Err(format!("CompactAtom r must be 0 or 1, got {}", self.r));
        }
        Ok(SurfaceWireAtom { var: self.v.clone(), op: self.o, val: self.x, rev: self.r == 1 })
    }
}

/// Compact branch (`n=0|1` negation, `j="&"|"|"`, `a` atoms).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompactBranch {
    pub n: u8,
    pub j: CompactJoin,
    pub a: Vec<CompactAtom>,
}

impl CompactBranch {
    pub fn new(n: u8, j: CompactJoin, a: Vec<CompactAtom>) -> Self {
        Self { n, j, a }
    }

    pub fn from_wire(b: &SurfaceWireBranch) -> Self {
        Self {
            n: u8::from(b.neg),
            j: b.join.into(),
            a: b.atoms.iter().map(CompactAtom::from_wire).collect(),
        }
    }

    pub fn to_wire(&self) -> Result<SurfaceWireBranch, String> {
        if self.n > 1 {
            return Err(format!("CompactBranch n must be 0 or 1, got {}", self.n));
        }
        let atoms = self.a.iter().map(CompactAtom::to_wire).collect::<Result<Vec<_>, _>>()?;
        Ok(SurfaceWireBranch { neg: self.n == 1, join: self.j.into(), atoms })
    }
}

/// Ultra-compact, recursion-free `LLGuidance`-safe `SurfaceIR` v2 wire proposal.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompactSirProposal {
    pub s: CompactStatus,
    pub g: Vec<CompactAtom>,
    pub o: CompactOp,
    pub b: Vec<CompactBranch>,
}

impl CompactSirProposal {
    pub fn ground(g: Vec<CompactAtom>, o: CompactOp, b: Vec<CompactBranch>) -> Self {
        Self { s: CompactStatus::Ground, g, o, b }
    }

    pub fn abstain_contradiction() -> Self {
        Self { s: CompactStatus::AbstainContradiction, g: vec![], o: CompactOp::Or, b: vec![] }
    }

    pub fn abstain_ambiguous() -> Self {
        Self { s: CompactStatus::AbstainAmbiguous, g: vec![], o: CompactOp::Or, b: vec![] }
    }

    pub fn from_surface_wire(w: &SurfaceWireProposal) -> Self {
        Self {
            s: w.status.into(),
            g: w.guard.iter().map(CompactAtom::from_wire).collect(),
            o: w.op.into(),
            b: w.branches.iter().map(CompactBranch::from_wire).collect(),
        }
    }

    pub fn from_core_cir(cir: &CirProposal) -> Self {
        Self::from_surface_wire(&SurfaceWireProposal::from_core_cir(cir))
    }

    pub fn from_descriptor_proposal(dp: &DescriptorProposal) -> Self {
        Self::from_surface_wire(&SurfaceWireProposal::from_descriptor_proposal(dp))
    }

    pub fn to_surface_wire(&self) -> Result<SurfaceWireProposal, String> {
        let guard = self.g.iter().map(CompactAtom::to_wire).collect::<Result<Vec<_>, _>>()?;
        let branches = self.b.iter().map(CompactBranch::to_wire).collect::<Result<Vec<_>, _>>()?;
        Ok(SurfaceWireProposal { status: self.s.into(), guard, op: self.o.into(), branches })
    }

    /// Losslessly lower `CompactSirProposal` to `SurfaceIrProposal` bound to `desc`.
    pub fn to_surface_ir(&self, desc: &SpecFrameDescriptor) -> Result<SurfaceIrProposal, String> {
        self.to_surface_wire()?.to_surface_ir(desc)
    }
}

/// Strict draft-07, recursion-free `LLGuidance`-safe JSON Schema for `CompactSirProposal`.
pub fn compact_sir_json_schema_for_descriptor(desc: &SpecFrameDescriptor) -> Value {
    let var_names: Vec<Value> = desc.variables.iter().map(|v| json!(v.name)).collect();
    let (min_val, max_val) = desc.variables.iter().fold((i64::MAX, i64::MIN), |(lo, hi), v| {
        let (a, b) = v.bounds();
        (lo.min(a), hi.max(b))
    });
    let (min_val, max_val) = if min_val > max_val { (0, 100) } else { (min_val, max_val) };
    let atom = json!({
        "type": "object",
        "properties": {
            "v": { "type": "string", "enum": var_names },
            "o": { "type": "string", "enum": ["<", "<=", ">", ">=", "==", "!="] },
            "x": { "type": "integer", "minimum": min_val, "maximum": max_val },
            "r": { "type": "integer", "minimum": 0, "maximum": 1 }
        },
        "required": ["v", "o", "x", "r"],
        "additionalProperties": false
    });
    let branch = json!({
        "type": "object",
        "properties": {
            "n": { "type": "integer", "minimum": 0, "maximum": 1 },
            "j": { "type": "string", "enum": ["&", "|"] },
            "a": { "type": "array", "maxItems": 4, "items": atom.clone() }
        },
        "required": ["n", "j", "a"],
        "additionalProperties": false
    });
    json!({
        "type": "object",
        "properties": {
            "s": { "type": "string", "enum": ["g", "c", "a"] },
            "g": { "type": "array", "maxItems": 4, "items": atom },
            "o": { "type": "string", "enum": ["&", "|", "!", "^", "=>", "uw", "us"] },
            "b": { "type": "array", "maxItems": 4, "items": branch }
        },
        "required": ["s", "g", "o", "b"],
        "additionalProperties": false
    })
}

/// Strictly parse and range-check (`r,n in 0..=1`) a `CompactSirProposal` JSON payload.
pub fn parse_compact_sir_proposal(raw: &str) -> Result<CompactSirProposal, String> {
    let parsed = serde_json::from_str::<CompactSirProposal>(raw.trim())
        .map_err(|e| format!("invalid CompactSirProposal JSON: {e}"))?;
    let _ = parsed.to_surface_wire()?;
    Ok(parsed)
}
