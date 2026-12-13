//! Digest-bound finite-domain `SpecFrameDescriptor` and bijective variable renaming.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use leonardo_core::{
    ContentDigest,
    canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher},
};
use leonardo_verify::z3_adapter::{SmtSort, SmtVal, SmtVar};
use serde::{Deserialize, Serialize};

use super::{CmpOp, VarName};

/// Maximum finite integer span (`max - min`) supported for exact Boolean projection replay.
pub const MAX_BOUNDED_INT_SPAN: i64 = 10_000;

/// Finite-domain sort for a single public observable variable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DomainVarKind {
    Bool,
    BoundedInt { min: i64, max: i64 },
}

/// Typed variable declaration inside a `SpecFrameDescriptor`.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct DomainVarSpec {
    pub name: String,
    pub kind: DomainVarKind,
}

impl DomainVarSpec {
    pub fn bool_var(name: impl Into<String>) -> Self {
        Self { name: name.into(), kind: DomainVarKind::Bool }
    }

    pub fn bounded_int(name: impl Into<String>, min: i64, max: i64) -> Self {
        Self { name: name.into(), kind: DomainVarKind::BoundedInt { min, max } }
    }

    pub fn is_bool(&self) -> bool {
        matches!(self.kind, DomainVarKind::Bool)
    }

    pub fn bounds(&self) -> (i64, i64) {
        match self.kind {
            DomainVarKind::Bool => (0, 1),
            DomainVarKind::BoundedInt { min, max } => (min, max),
        }
    }

    pub fn smt_sort(&self) -> SmtSort {
        if self.is_bool() { SmtSort::Bool } else { SmtSort::Int }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !is_valid_ident(&self.name) {
            return Err(format!("invalid variable identifier '{}'", self.name));
        }
        if let DomainVarKind::BoundedInt { min, max } = self.kind {
            if min > max {
                return Err(format!("variable '{}' has empty bounds [{min}, {max}]", self.name));
            }
            let span = max
                .checked_sub(min)
                .ok_or_else(|| format!("variable '{}' bounds overflow i64 span", self.name))?;
            if span > MAX_BOUNDED_INT_SPAN {
                return Err(format!(
                    "variable '{}' span {span} exceeds finite cap {MAX_BOUNDED_INT_SPAN}",
                    self.name
                ));
            }
        }
        Ok(())
    }

    pub fn validate_const(&self, val: i64) -> Result<(), String> {
        let (lo, hi) = self.bounds();
        if val < lo || val > hi {
            return Err(format!("value {val} out of domain [{lo}, {hi}] for '{}'", self.name));
        }
        Ok(())
    }

    pub fn validate_op(&self, op: CmpOp) -> Result<(), String> {
        if self.is_bool() && !matches!(op, CmpOp::Eq | CmpOp::Ne) {
            return Err(format!(
                "boolean observable '{}' does not permit ordering operator '{}'",
                self.name,
                op.as_str()
            ));
        }
        Ok(())
    }

    pub fn validate_smt_val(&self, val: &SmtVal) -> bool {
        match (self.kind, val) {
            (DomainVarKind::Bool, SmtVal::Bool(_)) => true,
            (DomainVarKind::BoundedInt { min, max }, SmtVal::Int(n)) => *n >= min && *n <= max,
            _ => false,
        }
    }
}

/// Typed finite Boolean + bounded-integer product domain bound to its canonical SHA-256 digest.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SpecFrameDescriptor {
    pub frame_id: String,
    pub epoch: u64,
    pub authority_tag: String,
    pub variables: Vec<DomainVarSpec>,
}

/// Verified bijective variable rename mapping between two `SpecFrameDescriptor`s.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BijectiveRename {
    pub source_digest: ContentDigest,
    pub target_descriptor: SpecFrameDescriptor,
    pub forward: BTreeMap<String, String>,
    pub inverse: BTreeMap<String, String>,
}

impl BijectiveRename {
    pub fn rename_var(&self, name: &str) -> Result<String, String> {
        self.forward
            .get(name)
            .cloned()
            .ok_or_else(|| format!("variable '{name}' missing from bijective rename map"))
    }

    pub fn rename_valuation(&self, obs: &BTreeMap<String, SmtVal>) -> Result<BTreeMap<String, SmtVal>, String> {
        let mut out = BTreeMap::new();
        for (old_name, new_name) in &self.forward {
            let val = obs
                .get(old_name)
                .ok_or_else(|| format!("valuation missing variable '{old_name}'"))?;
            out.insert(new_name.clone(), val.clone());
        }
        Ok(out)
    }

    pub fn unrename_valuation(&self, obs: &BTreeMap<String, SmtVal>) -> Result<BTreeMap<String, SmtVal>, String> {
        let mut out = BTreeMap::new();
        for (new_name, old_name) in &self.inverse {
            let val = obs
                .get(new_name)
                .ok_or_else(|| format!("renamed valuation missing variable '{new_name}'"))?;
            out.insert(old_name.clone(), val.clone());
        }
        Ok(out)
    }
}

impl SpecFrameDescriptor {
    /// Legacy 8-variable access-control domain matching `VarName::ALL` with 100% wire & decision parity.
    pub fn legacy_access_v1() -> Self {
        let variables = VarName::ALL
            .iter()
            .map(|&v| {
                if v.is_bool() {
                    DomainVarSpec::bool_var(v.as_str())
                } else {
                    let (lo, hi) = v.domain_bounds();
                    DomainVarSpec::bounded_int(v.as_str(), lo, hi)
                }
            })
            .collect();
        Self {
            frame_id: "legacy_access_v1".into(),
            epoch: 1,
            authority_tag: "leonardo.access.v1".into(),
            variables,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.frame_id.trim().is_empty() {
            return Err("frame_id must be non-empty".into());
        }
        if self.authority_tag.trim().is_empty() {
            return Err("authority_tag must be non-empty".into());
        }
        if self.variables.is_empty() {
            return Err("SpecFrameDescriptor must declare at least one variable".into());
        }
        let mut seen = BTreeSet::new();
        for v in &self.variables {
            v.validate()?;
            if !seen.insert(v.name.as_str()) {
                return Err(format!("duplicate variable '{}' in SpecFrameDescriptor", v.name));
            }
        }
        Ok(())
    }

    /// Canonical domain-separated SHA-256 digest binding frame identity, epoch, authority, and domain.
    pub fn digest(&self) -> ContentDigest {
        let mut h = CanonicalHasher::new("leonardo.spec_frame_descriptor", CANONICAL_ENCODING_VERSION);
        h.update_str(&self.frame_id);
        h.update_u64(self.epoch);
        h.update_str(&self.authority_tag);
        h.update_u64(self.variables.len() as u64);
        for v in &self.variables {
            h.update_str(&v.name);
            match v.kind {
                DomainVarKind::Bool => h.update_u32(0),
                DomainVarKind::BoundedInt { min, max } => {
                    h.update_u32(1);
                    h.update_i64(min);
                    h.update_i64(max);
                }
            }
        }
        h.finish()
    }

    pub fn digest_hex(&self) -> String {
        self.digest().to_hex()
    }

    pub fn var(&self, name: &str) -> Option<&DomainVarSpec> {
        self.variables.iter().find(|v| v.name == name)
    }

    pub fn contains_var(&self, name: &str) -> bool {
        self.var(name).is_some()
    }

    pub fn smt_vars(&self) -> Vec<SmtVar> {
        self.variables
            .iter()
            .map(|v| SmtVar { name: v.name.clone(), sort: v.smt_sort() })
            .collect()
    }

    /// Reachable domain `D(u)` in SMT-LIB2; matches legacy `domain_smt2()` verbatim on `legacy_access_v1`.
    pub fn domain_smt2(&self) -> String {
        let mut clauses = Vec::new();
        for v in &self.variables {
            if let DomainVarKind::BoundedInt { min, max } = v.kind {
                clauses.push(format!("(>= {} {})", v.name, fmt_smt_int(min)));
                clauses.push(format!("(<= {} {})", v.name, fmt_smt_int(max)));
            }
        }
        match clauses.len() {
            0 => "true".into(),
            1 => clauses.remove(0),
            _ => format!("(and {})", clauses.join(" ")),
        }
    }

    /// Independent Rust evaluator for the finite reachable domain `D(u)`.
    pub fn eval_domain(&self, obs: &BTreeMap<String, SmtVal>) -> bool {
        self.variables
            .iter()
            .all(|v| obs.get(&v.name).is_some_and(|val| v.validate_smt_val(val)))
    }

    /// True if all variable names and bounds match `VarName::ALL` (allowing legacy `CirProposal` wire output).
    pub fn is_legacy_access_compatible(&self) -> bool {
        self.variables == Self::legacy_access_v1().variables
    }

    /// Construct a bijectively renamed descriptor (`alpha`-renaming) preserving all sorts and bounds.
    pub fn rename_bijectively(
        &self,
        new_frame_id: impl Into<String>,
        mapping: &BTreeMap<String, String>,
    ) -> Result<BijectiveRename, String> {
        self.validate()?;
        if mapping.len() != self.variables.len() {
            return Err(format!(
                "bijective rename expected {} entries, got {}",
                self.variables.len(),
                mapping.len()
            ));
        }
        let mut forward = BTreeMap::new();
        let mut inverse = BTreeMap::new();
        let mut renamed_vars = Vec::with_capacity(self.variables.len());
        for v in &self.variables {
            let new_name = mapping
                .get(&v.name)
                .ok_or_else(|| format!("bijective rename missing variable '{}'", v.name))?;
            if !is_valid_ident(new_name) {
                return Err(format!("invalid renamed identifier '{new_name}'"));
            }
            if inverse.insert(new_name.clone(), v.name.clone()).is_some() {
                return Err(format!("non-injective rename target '{new_name}'"));
            }
            forward.insert(v.name.clone(), new_name.clone());
            renamed_vars.push(DomainVarSpec { name: new_name.clone(), kind: v.kind });
        }
        let target_descriptor = Self {
            frame_id: new_frame_id.into(),
            epoch: self.epoch,
            authority_tag: self.authority_tag.clone(),
            variables: renamed_vars,
        };
        target_descriptor.validate()?;
        Ok(BijectiveRename { source_digest: self.digest(), target_descriptor, forward, inverse })
    }

    /// Produce an epoch `e+1` amended descriptor adding a new distinguishing variable.
    pub fn amend_with_var(
        &self,
        new_var: DomainVarSpec,
        new_authority_tag: impl Into<String>,
    ) -> Result<Self, String> {
        self.validate()?;
        new_var.validate()?;
        if self.contains_var(&new_var.name) {
            return Err(format!("variable '{}' already exists in frame", new_var.name));
        }
        let mut variables = self.variables.clone();
        variables.push(new_var);
        let amended = Self {
            frame_id: self.frame_id.clone(),
            epoch: self.epoch.saturating_add(1),
            authority_tag: new_authority_tag.into(),
            variables,
        };
        amended.validate()?;
        Ok(amended)
    }
}

pub(crate) fn fmt_smt_int(v: i64) -> String {
    if v < 0 { format!("(- {})", v.unsigned_abs()) } else { v.to_string() }
}

pub(crate) fn is_valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else { return false };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
