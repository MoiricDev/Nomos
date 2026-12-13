//! Typed Constraint Intermediate Representation (CIR), JSON Schema, exact evaluator,
//! Z3 SMT-LIB2 lowering, and Varisat definitional BoolCircuit lowering.

mod bool_proj;
pub mod descriptor;
pub mod descriptor_atom;
pub mod descriptor_proj;
mod proposal;
mod schema;

pub use bool_proj::BoolProjection;
pub use descriptor::{
    BijectiveRename, DomainVarKind, DomainVarSpec, MAX_BOUNDED_INT_SPAN, SpecFrameDescriptor,
};
pub use descriptor_atom::{DescriptorAtom, DescriptorProposal};
pub use descriptor_proj::DescriptorBoolProjection;
pub use proposal::{
    CirProposal, ProposalStatus, build_diff_smt_spec, conj_smt2, dnf_smt2, domain_smt2,
    eval_domain, public_smt_vars,
};
pub use schema::{cir_json_schema, parse_cir_proposal};

use std::collections::BTreeMap;
use std::fmt;

use leonardo_verify::z3_adapter::{SmtSort, SmtVal};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VarName {
    RoleLevel,
    RiskScore,
    LoadPct,
    QuotaUsed,
    Mfa,
    Verified,
    Emergency,
    Sandboxed,
}

impl VarName {
    pub const ALL: [VarName; 8] = [
        VarName::RoleLevel,
        VarName::RiskScore,
        VarName::LoadPct,
        VarName::QuotaUsed,
        VarName::Mfa,
        VarName::Verified,
        VarName::Emergency,
        VarName::Sandboxed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::RoleLevel => "role_level",
            Self::RiskScore => "risk_score",
            Self::LoadPct => "load_pct",
            Self::QuotaUsed => "quota_used",
            Self::Mfa => "mfa",
            Self::Verified => "verified",
            Self::Emergency => "emergency",
            Self::Sandboxed => "sandboxed",
        }
    }

    pub fn is_bool(self) -> bool {
        matches!(
            self,
            Self::Mfa | Self::Verified | Self::Emergency | Self::Sandboxed
        )
    }

    pub fn domain_bounds(self) -> (i64, i64) {
        match self {
            Self::RoleLevel => (0, 5),
            Self::RiskScore => (0, 100),
            Self::LoadPct => (0, 100),
            Self::QuotaUsed => (0, 100),
            Self::Mfa | Self::Verified | Self::Emergency | Self::Sandboxed => (0, 1),
        }
    }

    pub fn smt_sort(self) -> SmtSort {
        if self.is_bool() {
            SmtSort::Bool
        } else {
            SmtSort::Int
        }
    }
}

impl fmt::Display for VarName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Comparison operators in CIR atoms.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum CmpOp {
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = "<=")]
    Le,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = ">=")]
    Ge,
    #[serde(rename = "==")]
    Eq,
    #[serde(rename = "!=")]
    Ne,
}

impl CmpOp {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Eq => "==",
            Self::Ne => "!=",
        }
    }

    pub fn negate(self) -> Self {
        match self {
            Self::Lt => Self::Ge,
            Self::Le => Self::Gt,
            Self::Gt => Self::Le,
            Self::Ge => Self::Lt,
            Self::Eq => Self::Ne,
            Self::Ne => Self::Eq,
        }
    }
}

/// Single typed comparison over a public observable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CirAtom {
    pub var: VarName,
    pub op: CmpOp,
    pub val: i64,
}

impl CirAtom {
    pub fn new(var: VarName, op: CmpOp, val: i64) -> Self {
        Self { var, op, val }
    }

    pub fn bool_is(var: VarName, b: bool) -> Self {
        Self {
            var,
            op: CmpOp::Eq,
            val: if b { 1 } else { 0 },
        }
    }

    pub fn negate(self) -> Self {
        if self.var.is_bool() {
            let cur = match self.op {
                CmpOp::Eq => self.val == 1,
                CmpOp::Ne => self.val == 0,
                _ => self.val == 1,
            };
            Self::bool_is(self.var, !cur)
        } else {
            Self {
                var: self.var,
                op: self.op.negate(),
                val: self.val,
            }
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let (lo, hi) = self.var.domain_bounds();
        if self.val < lo || self.val > hi {
            return Err(format!(
                "value {} out of frozen domain [{lo}, {hi}] for '{}'",
                self.val, self.var
            ));
        }
        if self.var.is_bool() && !matches!(self.op, CmpOp::Eq | CmpOp::Ne) {
            return Err(format!(
                "boolean observable '{}' does not permit ordering operator '{}'",
                self.var,
                self.op.as_str()
            ));
        }
        Ok(())
    }

    pub fn eval(&self, obs: &BTreeMap<String, SmtVal>) -> bool {
        let Some(v) = obs.get(self.var.as_str()) else {
            return false;
        };
        match v {
            SmtVal::Bool(b) => {
                let target = self.val != 0;
                match self.op {
                    CmpOp::Eq => *b == target,
                    CmpOp::Ne => *b != target,
                    _ => false,
                }
            }
            SmtVal::Int(n) => match self.op {
                CmpOp::Lt => *n < self.val,
                CmpOp::Le => *n <= self.val,
                CmpOp::Gt => *n > self.val,
                CmpOp::Ge => *n >= self.val,
                CmpOp::Eq => *n == self.val,
                CmpOp::Ne => *n != self.val,
            },
        }
    }

    pub fn to_smt2(&self) -> String {
        let name = self.var.as_str();
        if self.var.is_bool() {
            let want_true = match self.op {
                CmpOp::Eq => self.val == 1,
                CmpOp::Ne => self.val == 0,
                _ => false,
            };
            if want_true {
                name.to_string()
            } else {
                format!("(not {name})")
            }
        } else {
            let val_s = if self.val < 0 {
                format!("(- {})", -self.val)
            } else {
                self.val.to_string()
            };
            match self.op {
                CmpOp::Lt => format!("(< {name} {val_s})"),
                CmpOp::Le => format!("(<= {name} {val_s})"),
                CmpOp::Gt => format!("(> {name} {val_s})"),
                CmpOp::Ge => format!("(>= {name} {val_s})"),
                CmpOp::Eq => format!("(= {name} {val_s})"),
                CmpOp::Ne => format!("(not (= {name} {val_s}))"),
            }
        }
    }
}

