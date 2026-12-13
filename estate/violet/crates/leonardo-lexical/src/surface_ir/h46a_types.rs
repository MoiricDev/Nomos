//! Compact wire status, branch join, branch structs, and canonical atom parser/formatter
//! for Study X-46 `H46a + unsat`.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

use crate::cir::CmpOp;

use super::ast::flip_cmp_op;
use super::wire::{SurfaceWireAtom, WireJoin};

/// Decision-first status sort (`sat` opens atom grammar; `unsat`/`contradiction`/`abstain` terminate immediately).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum H46aStatus {
    Sat,
    Unsat,
    Contradiction,
    Abstain,
}

/// Combined branch negation + join (`"&"` = conj, `"|"` = disj, `"!&"` = nand, `"!|"` = nor).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum H46aBranchJoin {
    #[serde(rename = "&")]
    And,
    #[serde(rename = "|")]
    Or,
    #[serde(rename = "!&")]
    Nand,
    #[serde(rename = "!|")]
    Nor,
}

impl H46aBranchJoin {
    pub fn from_wire(neg: bool, join: WireJoin) -> Self {
        match (neg, join) {
            (false, WireJoin::And) => Self::And,
            (false, WireJoin::Or) => Self::Or,
            (true, WireJoin::And) => Self::Nand,
            (true, WireJoin::Or) => Self::Nor,
        }
    }

    pub fn to_wire(self) -> (bool, WireJoin) {
        match self {
            Self::And => (false, WireJoin::And),
            Self::Or => (false, WireJoin::Or),
            Self::Nand => (true, WireJoin::And),
            Self::Nor => (true, WireJoin::Or),
        }
    }
}

/// Compact branch (`j` in `{"&","|","!&","!|"}`, `a` vector of canonical `"<var><op><val>"` atoms).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct H46aBranch {
    pub j: H46aBranchJoin,
    pub a: Vec<String>,
}

/// Configurable schema cardinality limits for `H46aProposal` validation and JSON Schema generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct H46aSchemaLimits {
    pub max_guard_atoms: usize,
    pub min_branches: usize,
    pub max_branches: usize,
    pub min_branch_atoms: usize,
    pub max_branch_atoms: usize,
}

impl Default for H46aSchemaLimits {
    fn default() -> Self {
        Self {
            max_guard_atoms: 4,
            min_branches: 1,
            max_branches: 4,
            min_branch_atoms: 1,
            max_branch_atoms: 4,
        }
    }
}

pub fn format_canonical_atom(a: &SurfaceWireAtom) -> String {
    let op = if a.rev { flip_cmp_op(a.op) } else { a.op };
    format!("{}{}{}", a.var, op.as_str(), a.val)
}

pub fn parse_h46a_atom(raw: &str) -> Result<SurfaceWireAtom, String> {
    let s = raw.trim();
    const OPS: [(&str, CmpOp); 6] = [
        ("<=", CmpOp::Le),
        (">=", CmpOp::Ge),
        ("==", CmpOp::Eq),
        ("!=", CmpOp::Ne),
        ("<", CmpOp::Lt),
        (">", CmpOp::Gt),
    ];
    for (tok, op) in OPS {
        if let Some((lhs, rhs)) = s.split_once(tok) {
            let var = lhs.trim();
            if var.is_empty() || !var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(format!("invalid H46a variable name '{var}' in '{s}'"));
            }
            let val = rhs
                .trim()
                .parse::<i64>()
                .map_err(|_| format!("invalid H46a integer value '{rhs}' in '{s}'"))?;
            return Ok(SurfaceWireAtom::var_cmp(var, op, val));
        }
    }
    Err(format!("invalid H46a atom '{s}' (expected <var><op><int>)"))
}
