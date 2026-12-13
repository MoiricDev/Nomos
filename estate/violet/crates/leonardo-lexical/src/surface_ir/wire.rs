//! Recursion-free `LLGuidance`-safe `SurfaceIR` wire format, JSON Schema generator,
//! lossless `SurfaceWireProposal -> SurfaceIrProposal` lowering, and `CoreCIR` round-trip.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cir::{CirProposal, CmpOp, DescriptorProposal, ProposalStatus, SpecFrameDescriptor};

use super::ast::{SurfaceAtom, SurfaceExpr};
use super::proposal::SurfaceIrProposal;

/// Single bidirectional comparison atom (`rev=false` -> `var <op> val`, `rev=true` -> `val <op> var`).
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceWireAtom {
    pub var: String,
    pub op: CmpOp,
    pub val: i64,
    pub rev: bool,
}

impl SurfaceWireAtom {
    pub fn var_cmp(var: impl Into<String>, op: CmpOp, val: i64) -> Self {
        Self { var: var.into(), op, val, rev: false }
    }
    pub fn const_cmp(val: i64, op: CmpOp, var: impl Into<String>) -> Self {
        Self { var: var.into(), op, val, rev: true }
    }
    pub fn bool_var(var: impl Into<String>, expected: bool) -> Self {
        Self { var: var.into(), op: CmpOp::Eq, val: i64::from(expected), rev: false }
    }
    pub fn bool_const_lhs(expected: bool, op: CmpOp, var: impl Into<String>) -> Self {
        Self { var: var.into(), op, val: i64::from(expected), rev: true }
    }

    pub fn to_surface_atom(&self, desc: &SpecFrameDescriptor) -> Result<SurfaceAtom, String> {
        let spec = desc
            .var(&self.var)
            .ok_or_else(|| format!("unknown variable '{}' for frame '{}'", self.var, desc.frame_id))?;
        spec.validate_op(self.op)?;
        let atom = if spec.is_bool() {
            if self.val != 0 && self.val != 1 {
                return Err(format!("boolean variable '{}' requires val 0/1, got {}", self.var, self.val));
            }
            let b = self.val != 0;
            if self.rev {
                SurfaceAtom::bool_const_lhs(b, self.op, &self.var)
            } else {
                SurfaceAtom::bool_var(&self.var, if self.op == CmpOp::Eq { b } else { !b })
            }
        } else {
            spec.validate_const(self.val)?;
            if self.rev {
                SurfaceAtom::const_cmp(self.val, self.op, &self.var)
            } else {
                SurfaceAtom::var_cmp(&self.var, self.op, self.val)
            }
        };
        atom.normalize_to_descriptor(desc)?;
        Ok(atom)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireJoin {
    And,
    Or,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceWireBranch {
    pub neg: bool,
    pub join: WireJoin,
    pub atoms: Vec<SurfaceWireAtom>,
}

impl SurfaceWireBranch {
    pub fn new(neg: bool, join: WireJoin, atoms: Vec<SurfaceWireAtom>) -> Self {
        Self { neg, join, atoms }
    }
    pub fn and(atoms: Vec<SurfaceWireAtom>) -> Self {
        Self { neg: false, join: WireJoin::And, atoms }
    }
    pub fn or(atoms: Vec<SurfaceWireAtom>) -> Self {
        Self { neg: false, join: WireJoin::Or, atoms }
    }

    pub fn to_surface_expr(&self, desc: &SpecFrameDescriptor) -> Result<SurfaceExpr, String> {
        if self.atoms.is_empty() || self.atoms.len() > 8 {
            return Err(format!("SurfaceWireBranch requires 1..=8 atoms (got {})", self.atoms.len()));
        }
        let mut exprs: Vec<SurfaceExpr> = self
            .atoms
            .iter()
            .map(|a| a.to_surface_atom(desc).map(SurfaceExpr::atom))
            .collect::<Result<_, _>>()?;
        let inner = if exprs.len() == 1 {
            exprs.remove(0)
        } else {
            match self.join {
                WireJoin::And => SurfaceExpr::and(exprs),
                WireJoin::Or => SurfaceExpr::or(exprs),
            }
        };
        Ok(if self.neg { SurfaceExpr::not(inner) } else { inner })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceWireOp {
    And,
    Or,
    Not,
    Xor,
    Implies,
    UnlessWeak,
    UnlessStrict,
}

/// Recursion-free `LLGuidance`-safe `SurfaceIR` wire proposal.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceWireProposal {
    pub status: ProposalStatus,
    pub guard: Vec<SurfaceWireAtom>,
    pub op: SurfaceWireOp,
    pub branches: Vec<SurfaceWireBranch>,
}

impl SurfaceWireProposal {
    pub fn ground(guard: Vec<SurfaceWireAtom>, op: SurfaceWireOp, branches: Vec<SurfaceWireBranch>) -> Self {
        Self { status: ProposalStatus::Ground, guard, op, branches }
    }
    pub fn abstain_contradiction() -> Self {
        Self { status: ProposalStatus::AbstainContradiction, guard: vec![], op: SurfaceWireOp::Or, branches: vec![] }
    }
    pub fn abstain_ambiguous() -> Self {
        Self { status: ProposalStatus::AbstainAmbiguous, guard: vec![], op: SurfaceWireOp::Or, branches: vec![] }
    }

    /// Convert any legacy `CirProposal` into an equivalent `SurfaceWireProposal`.
    pub fn from_core_cir(cir: &CirProposal) -> Self {
        if cir.status != ProposalStatus::Ground {
            return Self { status: cir.status, guard: vec![], op: SurfaceWireOp::Or, branches: vec![] };
        }
        let guard = cir.precondition.iter().map(|a| SurfaceWireAtom::var_cmp(a.var.as_str(), a.op, a.val)).collect();
        let branches = cir
            .rule_dnf
            .iter()
            .map(|c| SurfaceWireBranch::and(c.iter().map(|a| SurfaceWireAtom::var_cmp(a.var.as_str(), a.op, a.val)).collect()))
            .collect();
        Self { status: ProposalStatus::Ground, guard, op: SurfaceWireOp::Or, branches }
    }

    /// Convert any `DescriptorProposal` into an equivalent `SurfaceWireProposal`.
    pub fn from_descriptor_proposal(dp: &DescriptorProposal) -> Self {
        if dp.status != ProposalStatus::Ground {
            return Self { status: dp.status, guard: vec![], op: SurfaceWireOp::Or, branches: vec![] };
        }
        let guard = dp.precondition.iter().map(|a| SurfaceWireAtom::var_cmp(&a.var, a.op, a.val)).collect();
        let branches = dp
            .rule_dnf
            .iter()
            .map(|c| SurfaceWireBranch::and(c.iter().map(|a| SurfaceWireAtom::var_cmp(&a.var, a.op, a.val)).collect()))
            .collect();
        Self { status: ProposalStatus::Ground, guard, op: SurfaceWireOp::Or, branches }
    }

    /// Losslessly lower `SurfaceWireProposal` into `SurfaceIrProposal` bound to `desc`.
    pub fn to_surface_ir(&self, desc: &SpecFrameDescriptor) -> Result<SurfaceIrProposal, String> {
        desc.validate()?;
        let digest = Some(desc.digest_hex());
        match self.status {
            ProposalStatus::AbstainContradiction => return Ok(SurfaceIrProposal::abstain_contradiction(digest)),
            ProposalStatus::AbstainAmbiguous => return Ok(SurfaceIrProposal::abstain_ambiguous(digest)),
            ProposalStatus::Ground => {}
        }
        if self.guard.len() > 8 {
            return Err(format!("SurfaceWireProposal guard exceeds max 8 atoms ({})", self.guard.len()));
        }
        if self.branches.is_empty() || self.branches.len() > 8 {
            return Err(format!("SurfaceWireProposal ground requires 1..=8 branches (got {})", self.branches.len()));
        }
        let guard = if self.guard.is_empty() {
            None
        } else {
            let mut g: Vec<SurfaceExpr> = self
                .guard
                .iter()
                .map(|a| a.to_surface_atom(desc).map(SurfaceExpr::atom))
                .collect::<Result<_, _>>()?;
            Some(if g.len() == 1 { g.remove(0) } else { SurfaceExpr::and(g) })
        };
        let mut bs: Vec<SurfaceExpr> = self
            .branches
            .iter()
            .map(|b| b.to_surface_expr(desc))
            .collect::<Result<_, _>>()?;
        let rule = match self.op {
            SurfaceWireOp::And => if bs.len() == 1 { bs.remove(0) } else { SurfaceExpr::and(bs) },
            SurfaceWireOp::Or => if bs.len() == 1 { bs.remove(0) } else { SurfaceExpr::or(bs) },
            SurfaceWireOp::Not => {
                let inner = if bs.len() == 1 { bs.remove(0) } else { SurfaceExpr::or(bs) };
                SurfaceExpr::not(inner)
            }
            SurfaceWireOp::Xor | SurfaceWireOp::Implies | SurfaceWireOp::UnlessWeak | SurfaceWireOp::UnlessStrict => {
                if bs.len() != 2 {
                    return Err(format!("SurfaceWireOp::{:?} requires exactly 2 branches (got {})", self.op, bs.len()));
                }
                let rhs = bs.pop().expect("len 2");
                let lhs = bs.pop().expect("len 2");
                match self.op {
                    SurfaceWireOp::Xor => SurfaceExpr::xor(lhs, rhs),
                    SurfaceWireOp::Implies => SurfaceExpr::implies(lhs, rhs),
                    SurfaceWireOp::UnlessWeak => SurfaceExpr::unless(lhs, rhs, false),
                    SurfaceWireOp::UnlessStrict => SurfaceExpr::unless(lhs, rhs, true),
                    _ => unreachable!(),
                }
            }
        };
        Ok(SurfaceIrProposal::ground(guard, rule, digest))
    }
}

/// Strict, recursion-free `LLGuidance`-safe JSON Schema for `SurfaceWireProposal`.
pub fn surface_ir_json_schema_for_descriptor(desc: &SpecFrameDescriptor) -> Value {
    let var_names: Vec<Value> = desc.variables.iter().map(|v| json!(v.name)).collect();
    let (min_val, max_val) = desc.variables.iter().fold((i64::MAX, i64::MIN), |(lo, hi), v| {
        let (a, b) = v.bounds();
        (lo.min(a), hi.max(b))
    });
    let (min_val, max_val) = if min_val > max_val { (0, 100) } else { (min_val, max_val) };
    let atom = json!({
        "type": "object",
        "properties": {
            "var": { "type": "string", "enum": var_names },
            "op": { "type": "string", "enum": ["<", "<=", ">", ">=", "==", "!="] },
            "val": { "type": "integer", "minimum": min_val, "maximum": max_val },
            "rev": { "type": "boolean" }
        },
        "required": ["var", "op", "val", "rev"],
        "additionalProperties": false
    });
    let branch = json!({
        "type": "object",
        "properties": {
            "neg": { "type": "boolean" },
            "join": { "type": "string", "enum": ["and", "or"] },
            "atoms": { "type": "array", "maxItems": 4, "items": atom.clone() }
        },
        "required": ["neg", "join", "atoms"],
        "additionalProperties": false
    });
    json!({
        "type": "object",
        "properties": {
            "status": { "type": "string", "enum": ["ground", "abstain_contradiction", "abstain_ambiguous"] },
            "guard": { "type": "array", "maxItems": 4, "items": atom },
            "op": { "type": "string", "enum": ["and", "or", "not", "xor", "implies", "unless_weak", "unless_strict"] },
            "branches": { "type": "array", "maxItems": 4, "items": branch }
        },
        "required": ["status", "guard", "op", "branches"],
        "additionalProperties": false
    })
}

/// Strictly parse a compact `SurfaceWireProposal` JSON payload.
pub fn parse_surface_wire_proposal(raw: &str) -> Result<SurfaceWireProposal, String> {
    serde_json::from_str::<SurfaceWireProposal>(raw.trim())
        .map_err(|e| format!("invalid SurfaceWireProposal JSON: {e}"))
}
