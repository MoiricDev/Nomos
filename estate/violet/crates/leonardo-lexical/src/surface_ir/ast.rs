//! Typed `SurfaceIR` AST with bidirectional comparisons, negation, XOR, implication,
//! and directional `unless`.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

pub use super::proposal::SurfaceIrProposal;
use crate::cir::{BijectiveRename, CmpOp, DescriptorAtom, SpecFrameDescriptor};

/// Pre-allocation structural and lowering bounds for `SurfaceIR`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SurfaceLimits {
    pub max_depth: usize,
    pub max_nodes: usize,
    pub max_guard_atoms: usize,
    pub max_dnf_clauses: usize,
    pub max_atoms_per_clause: usize,
}

impl Default for SurfaceLimits {
    fn default() -> Self {
        Self {
            max_depth: 16,
            max_nodes: 128,
            max_guard_atoms: 8,
            max_dnf_clauses: 8,
            max_atoms_per_clause: 8,
        }
    }
}

/// Measured AST depth and node count for pre-allocation validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AstStats {
    pub depth: usize,
    pub nodes: usize,
}

/// Operand in a bidirectional `SurfaceAtom` comparison.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operand {
    Var { name: String },
    Int { value: i64 },
    Bool { value: bool },
}

/// Bidirectional atomic comparison supporting both `var <op> const` and `const <op> var`.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct SurfaceAtom {
    pub lhs: Operand,
    pub op: CmpOp,
    pub rhs: Operand,
}

impl SurfaceAtom {
    pub fn var_cmp(var: impl Into<String>, op: CmpOp, value: i64) -> Self {
        Self { lhs: Operand::Var { name: var.into() }, op, rhs: Operand::Int { value } }
    }

    pub fn const_cmp(value: i64, op: CmpOp, var: impl Into<String>) -> Self {
        Self { lhs: Operand::Int { value }, op, rhs: Operand::Var { name: var.into() } }
    }

    pub fn bool_var(var: impl Into<String>, expected: bool) -> Self {
        Self { lhs: Operand::Var { name: var.into() }, op: CmpOp::Eq, rhs: Operand::Bool { value: expected } }
    }

    pub fn bool_const_lhs(expected: bool, op: CmpOp, var: impl Into<String>) -> Self {
        Self { lhs: Operand::Bool { value: expected }, op, rhs: Operand::Var { name: var.into() } }
    }

    /// Normalize bidirectional `var <op> const` or `const <op> var` to canonical variable-left `DescriptorAtom`.
    pub fn normalize_to_descriptor(&self, desc: &SpecFrameDescriptor) -> Result<DescriptorAtom, String> {
        let (var_name, op, rhs) = match (&self.lhs, &self.rhs) {
            (Operand::Var { name }, Operand::Int { value }) => (name.as_str(), self.op, Ok(*value)),
            (Operand::Int { value }, Operand::Var { name }) => (name.as_str(), flip_cmp_op(self.op), Ok(*value)),
            (Operand::Var { name }, Operand::Bool { value }) => (name.as_str(), self.op, Err(*value)),
            (Operand::Bool { value }, Operand::Var { name }) => (name.as_str(), flip_cmp_op(self.op), Err(*value)),
            _ => return Err("SurfaceAtom must compare one variable against one typed constant".into()),
        };
        let spec = desc
            .var(var_name)
            .ok_or_else(|| format!("unknown variable '{var_name}' in frame '{}'", desc.frame_id))?;
        spec.validate_op(op)?;
        let val = match (spec.is_bool(), rhs) {
            (true, Err(b)) => i64::from(b),
            (true, Ok(n)) if n == 0 || n == 1 => n,
            (true, Ok(n)) => return Err(format!("boolean variable '{var_name}' cannot compare to {n}")),
            (false, Ok(n)) => {
                spec.validate_const(n)?;
                n
            }
            (false, Err(_)) => return Err(format!("integer variable '{var_name}' cannot compare to bool")),
        };
        let atom = DescriptorAtom::new(var_name, op, val);
        atom.validate(desc)?;
        Ok(atom)
    }

    pub fn rename_bijectively(&self, mapping: &BijectiveRename) -> Result<Self, String> {
        Ok(Self {
            lhs: rename_operand(&self.lhs, mapping)?,
            op: self.op,
            rhs: rename_operand(&self.rhs, mapping)?,
        })
    }
}

fn rename_operand(op: &Operand, mapping: &BijectiveRename) -> Result<Operand, String> {
    match op {
        Operand::Var { name } => Ok(Operand::Var { name: mapping.rename_var(name)? }),
        Operand::Int { value } => Ok(Operand::Int { value: *value }),
        Operand::Bool { value } => Ok(Operand::Bool { value: *value }),
    }
}

/// Flip a comparison operator when swapping operand sides (`c <op> v` <-> `v <flip(op)> c`).
pub const fn flip_cmp_op(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Lt => CmpOp::Gt,
        CmpOp::Le => CmpOp::Ge,
        CmpOp::Gt => CmpOp::Lt,
        CmpOp::Ge => CmpOp::Le,
        CmpOp::Eq => CmpOp::Eq,
        CmpOp::Ne => CmpOp::Ne,
    }
}

/// Structured Boolean formula over `SurfaceAtom`s before deterministic DNF lowering.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SurfaceExpr {
    Const { value: bool },
    Atom { atom: SurfaceAtom },
    Not { expr: Box<SurfaceExpr> },
    And { items: Vec<SurfaceExpr> },
    Or { items: Vec<SurfaceExpr> },
    Xor { lhs: Box<SurfaceExpr>, rhs: Box<SurfaceExpr> },
    Implies { antecedent: Box<SurfaceExpr>, consequent: Box<SurfaceExpr> },
    /// Explicit direction for `"main unless exception"`:
    /// - `biconditional == false`: weak one-directional `(!exception) => main` (`main || exception`).
    /// - `biconditional == true`: strict biconditional `main <=> !exception` (`main XOR exception`).
    Unless {
        main: Box<SurfaceExpr>,
        exception: Box<SurfaceExpr>,
        biconditional: bool,
    },
}

impl SurfaceExpr {
    pub fn atom(atom: SurfaceAtom) -> Self { Self::Atom { atom } }
    #[allow(clippy::should_implement_trait)]
    pub fn not(expr: Self) -> Self { Self::Not { expr: Box::new(expr) } }
    pub fn and(items: Vec<Self>) -> Self { Self::And { items } }
    pub fn or(items: Vec<Self>) -> Self { Self::Or { items } }
    pub fn xor(lhs: Self, rhs: Self) -> Self { Self::Xor { lhs: Box::new(lhs), rhs: Box::new(rhs) } }
    pub fn implies(antecedent: Self, consequent: Self) -> Self {
        Self::Implies { antecedent: Box::new(antecedent), consequent: Box::new(consequent) }
    }
    pub fn unless(main: Self, exception: Self, biconditional: bool) -> Self {
        Self::Unless { main: Box::new(main), exception: Box::new(exception), biconditional }
    }

    pub fn stats(&self) -> AstStats {
        match self {
            Self::Const { .. } | Self::Atom { .. } => AstStats { depth: 1, nodes: 1 },
            Self::Not { expr } => {
                let s = expr.stats();
                AstStats { depth: s.depth.saturating_add(1), nodes: s.nodes.saturating_add(1) }
            }
            Self::And { items } | Self::Or { items } => {
                let mut max_d = 0usize;
                let mut nodes = 1usize;
                for it in items {
                    let s = it.stats();
                    max_d = max_d.max(s.depth);
                    nodes = nodes.saturating_add(s.nodes);
                }
                AstStats { depth: max_d.saturating_add(1), nodes }
            }
            Self::Xor { lhs, rhs }
            | Self::Implies { antecedent: lhs, consequent: rhs }
            | Self::Unless { main: lhs, exception: rhs, .. } => {
                let a = lhs.stats();
                let b = rhs.stats();
                AstStats {
                    depth: a.depth.max(b.depth).saturating_add(1),
                    nodes: 1usize.saturating_add(a.nodes).saturating_add(b.nodes),
                }
            }
        }
    }

    pub fn rename_bijectively(&self, mapping: &BijectiveRename) -> Result<Self, String> {
        match self {
            Self::Const { value } => Ok(Self::Const { value: *value }),
            Self::Atom { atom } => Ok(Self::Atom { atom: atom.rename_bijectively(mapping)? }),
            Self::Not { expr } => Ok(Self::not(expr.rename_bijectively(mapping)?)),
            Self::And { items } => Ok(Self::and(
                items.iter().map(|e| e.rename_bijectively(mapping)).collect::<Result<Vec<_>, _>>()?,
            )),
            Self::Or { items } => Ok(Self::or(
                items.iter().map(|e| e.rename_bijectively(mapping)).collect::<Result<Vec<_>, _>>()?,
            )),
            Self::Xor { lhs, rhs } => {
                Ok(Self::xor(lhs.rename_bijectively(mapping)?, rhs.rename_bijectively(mapping)?))
            }
            Self::Implies { antecedent, consequent } => Ok(Self::implies(
                antecedent.rename_bijectively(mapping)?,
                consequent.rename_bijectively(mapping)?,
            )),
            Self::Unless { main, exception, biconditional } => Ok(Self::unless(
                main.rename_bijectively(mapping)?,
                exception.rename_bijectively(mapping)?,
                *biconditional,
            )),
        }
    }
}
