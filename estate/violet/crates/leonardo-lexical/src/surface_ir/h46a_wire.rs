//! Study X-46 `H46a + unsat` decision-first, sort-typed, `LLGuidance`-safe wire format
//! (`s: sat|unsat|contradiction|abstain`, exact integer-range regexes, configurable limits).
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cir::{
    CirProposal, DescriptorProposal, DomainVarKind, ProposalStatus, SpecFrameDescriptor,
};

use super::compact_wire::{CompactOp, CompactSirProposal};
pub use super::h46a_regex::exact_int_range_regex;
pub use super::h46a_types::{
    H46aBranch, H46aBranchJoin, H46aSchemaLimits, H46aStatus, format_canonical_atom,
    parse_h46a_atom,
};
use super::interp::surface_proposal_to_smt2;
use super::proposal::SurfaceIrProposal;
use super::wire::{SurfaceWireBranch, SurfaceWireOp, SurfaceWireProposal};

/// Decision-first, sort-typed `H46a + unsat` wire proposal (`<= 60` Qwen2.5 BPE completion tokens).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct H46aProposal {
    pub s: H46aStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub g: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub o: Option<CompactOp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub b: Vec<H46aBranch>,
}

impl H46aProposal {
    pub fn sat(g: Vec<String>, o: CompactOp, b: Vec<H46aBranch>) -> Self {
        Self {
            s: H46aStatus::Sat,
            g,
            o: Some(o),
            b,
        }
    }

    pub fn unsat() -> Self {
        Self {
            s: H46aStatus::Unsat,
            g: Vec::new(),
            o: None,
            b: Vec::new(),
        }
    }

    pub fn contradiction() -> Self {
        Self {
            s: H46aStatus::Contradiction,
            g: Vec::new(),
            o: None,
            b: Vec::new(),
        }
    }

    pub fn abstain() -> Self {
        Self {
            s: H46aStatus::Abstain,
            g: Vec::new(),
            o: None,
            b: Vec::new(),
        }
    }

    pub fn is_unsat(&self) -> bool {
        self.s == H46aStatus::Unsat
    }

    pub fn from_surface_wire(w: &SurfaceWireProposal) -> Self {
        match w.status {
            ProposalStatus::AbstainContradiction => return Self::contradiction(),
            ProposalStatus::AbstainAmbiguous => return Self::abstain(),
            ProposalStatus::Ground if w.branches.is_empty() => return Self::unsat(),
            ProposalStatus::Ground => {}
        }
        let g = w.guard.iter().map(format_canonical_atom).collect();
        let b = w
            .branches
            .iter()
            .map(|br| H46aBranch {
                j: H46aBranchJoin::from_wire(br.neg, br.join),
                a: br.atoms.iter().map(format_canonical_atom).collect(),
            })
            .collect();
        Self::sat(g, w.op.into(), b)
    }

    pub fn from_compact_sir(c: &CompactSirProposal) -> Result<Self, String> {
        Ok(Self::from_surface_wire(&c.to_surface_wire()?))
    }

    pub fn from_core_cir(cir: &CirProposal) -> Self {
        Self::from_surface_wire(&SurfaceWireProposal::from_core_cir(cir))
    }

    pub fn from_descriptor_proposal(dp: &DescriptorProposal) -> Self {
        Self::from_surface_wire(&SurfaceWireProposal::from_descriptor_proposal(dp))
    }

    pub fn to_surface_wire(&self) -> Result<SurfaceWireProposal, String> {
        self.to_surface_wire_with_limits(&H46aSchemaLimits::default())
    }

    pub fn to_surface_wire_with_limits(
        &self,
        limits: &H46aSchemaLimits,
    ) -> Result<SurfaceWireProposal, String> {
        match self.s {
            H46aStatus::Unsat | H46aStatus::Contradiction | H46aStatus::Abstain => {
                if !self.g.is_empty() || self.o.is_some() || !self.b.is_empty() {
                    let tag = match self.s {
                        H46aStatus::Unsat => "unsat",
                        H46aStatus::Contradiction => "contradiction",
                        H46aStatus::Abstain => "abstain",
                        H46aStatus::Sat => unreachable!(),
                    };
                    return Err(format!("H46a {tag} must omit g/o/b"));
                }
                Ok(match self.s {
                    H46aStatus::Abstain => SurfaceWireProposal::abstain_ambiguous(),
                    H46aStatus::Unsat | H46aStatus::Contradiction => {
                        SurfaceWireProposal::abstain_contradiction()
                    }
                    H46aStatus::Sat => unreachable!(),
                })
            }
            H46aStatus::Sat => {
                let op: SurfaceWireOp = self
                    .o
                    .ok_or_else(|| "H46a sat requires top-level operator `o`".to_string())?
                    .into();
                if self.b.len() < limits.min_branches || self.b.len() > limits.max_branches {
                    return Err(format!(
                        "H46a sat requires {}..={} branches, got {}",
                        limits.min_branches,
                        limits.max_branches,
                        self.b.len()
                    ));
                }
                if self.g.len() > limits.max_guard_atoms {
                    return Err(format!(
                        "H46a guard exceeds {} atoms ({})",
                        limits.max_guard_atoms,
                        self.g.len()
                    ));
                }
                let guard = self
                    .g
                    .iter()
                    .map(|s| parse_h46a_atom(s))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut branches = Vec::with_capacity(self.b.len());
                for br in &self.b {
                    if br.a.len() < limits.min_branch_atoms || br.a.len() > limits.max_branch_atoms
                    {
                        return Err(format!(
                            "H46a branch requires {}..={} atoms, got {}",
                            limits.min_branch_atoms,
                            limits.max_branch_atoms,
                            br.a.len()
                        ));
                    }
                    let (neg, join) = br.j.to_wire();
                    let atoms =
                        br.a.iter()
                            .map(|s| parse_h46a_atom(s))
                            .collect::<Result<Vec<_>, _>>()?;
                    branches.push(SurfaceWireBranch { neg, join, atoms });
                }
                Ok(SurfaceWireProposal {
                    status: ProposalStatus::Ground,
                    guard,
                    op,
                    branches,
                })
            }
        }
    }

    pub fn to_surface_ir(&self, desc: &SpecFrameDescriptor) -> Result<SurfaceIrProposal, String> {
        self.to_surface_ir_with_limits(desc, &H46aSchemaLimits::default())
    }

    pub fn to_surface_ir_with_limits(
        &self,
        desc: &SpecFrameDescriptor,
        limits: &H46aSchemaLimits,
    ) -> Result<SurfaceIrProposal, String> {
        self.to_surface_wire_with_limits(limits)?
            .to_surface_ir(desc)
    }

    /// SMT-LIB2 encoding supporting explicit `unsat` (`false`) verification under Z3.
    pub fn to_smt2_checked(&self, desc: &SpecFrameDescriptor) -> Result<String, String> {
        self.to_smt2_checked_with_limits(desc, &H46aSchemaLimits::default())
    }

    pub fn to_smt2_checked_with_limits(
        &self,
        desc: &SpecFrameDescriptor,
        limits: &H46aSchemaLimits,
    ) -> Result<String, String> {
        match self.s {
            H46aStatus::Unsat | H46aStatus::Contradiction | H46aStatus::Abstain => {
                Ok("false".into())
            }
            H46aStatus::Sat => {
                let sir = self.to_surface_ir_with_limits(desc, limits)?;
                surface_proposal_to_smt2(&sir, desc)
            }
        }
    }
}

pub fn parse_h46a_proposal(raw: &str) -> Result<H46aProposal, String> {
    parse_h46a_proposal_with_limits(raw, &H46aSchemaLimits::default())
}

pub fn parse_h46a_proposal_with_limits(
    raw: &str,
    limits: &H46aSchemaLimits,
) -> Result<H46aProposal, String> {
    let parsed = serde_json::from_str::<H46aProposal>(raw.trim())
        .map_err(|e| format!("invalid H46aProposal JSON: {e}"))?;
    let _ = parsed.to_surface_wire_with_limits(limits)?;
    Ok(parsed)
}

/// Strict draft-07, recursion-free, sort-typed `LLGuidance`-safe JSON Schema for `H46aProposal`.
pub fn h46a_json_schema_for_descriptor(desc: &SpecFrameDescriptor) -> Value {
    h46a_json_schema_for_descriptor_with_limits(desc, &H46aSchemaLimits::default())
}

pub fn h46a_json_schema_for_descriptor_with_limits(
    desc: &SpecFrameDescriptor,
    limits: &H46aSchemaLimits,
) -> Value {
    let mut atom_variants: Vec<Value> = Vec::new();
    let bool_names: Vec<&str> = desc
        .variables
        .iter()
        .filter(|v| v.is_bool())
        .map(|v| v.name.as_str())
        .collect();
    if !bool_names.is_empty() {
        let pat = format!("^({})(==|!=)[01]$", bool_names.join("|"));
        atom_variants.push(json!({ "type": "string", "pattern": pat }));
    }
    let mut int_groups: Vec<(i64, i64, Vec<&str>)> = Vec::new();
    for v in &desc.variables {
        if let DomainVarKind::BoundedInt { min, max } = v.kind {
            if let Some((_, _, names)) = int_groups
                .iter_mut()
                .find(|(lo, hi, _)| *lo == min && *hi == max)
            {
                names.push(v.name.as_str());
            } else {
                int_groups.push((min, max, vec![v.name.as_str()]));
            }
        }
    }
    for (min, max, names) in int_groups {
        let pat = format!(
            "^({})(<=|>=|==|!=|<|>){}$",
            names.join("|"),
            exact_int_range_regex(min, max)
        );
        atom_variants.push(json!({ "type": "string", "pattern": pat }));
    }
    let atom_schema = if atom_variants.len() == 1 {
        atom_variants.remove(0)
    } else {
        json!({ "anyOf": atom_variants })
    };
    let branch_schema = json!({
        "type": "object",
        "properties": {
            "j": { "type": "string", "enum": ["&", "|", "!&", "!|"] },
            "a": { "type": "array", "minItems": limits.min_branch_atoms, "maxItems": limits.max_branch_atoms, "items": atom_schema.clone() }
        },
        "required": ["j", "a"],
        "additionalProperties": false
    });
    let sat_schema = json!({
        "type": "object",
        "properties": {
            "s": { "type": "string", "enum": ["sat"] },
            "g": { "type": "array", "maxItems": limits.max_guard_atoms, "items": atom_schema },
            "o": { "type": "string", "enum": ["&", "|", "!", "^", "=>", "uw", "us"] },
            "b": { "type": "array", "minItems": limits.min_branches, "maxItems": limits.max_branches, "items": branch_schema }
        },
        "required": ["s", "o", "b"],
        "additionalProperties": false
    });
    let short_branch = |tag: &str| {
        json!({
            "type": "object",
            "properties": { "s": { "type": "string", "enum": [tag] } },
            "required": ["s"],
            "additionalProperties": false
        })
    };
    json!({
        "oneOf": [sat_schema, short_branch("unsat"), short_branch("contradiction"), short_branch("abstain")]
    })
}
