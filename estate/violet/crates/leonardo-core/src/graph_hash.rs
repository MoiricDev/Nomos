//! Canonical SHA-256 hashing of `CanonicalStateGraph`.

use crate::canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher, ContentDigest};
use crate::graph::{Assertion, CanonicalStateGraph, ConstraintKind, ConstraintSpec};

impl CanonicalStateGraph {
    pub fn digest(&self) -> ContentDigest {
        let mut h = CanonicalHasher::new("leonardo.state_graph", CANONICAL_ENCODING_VERSION);
        h.update_u64(self.vertices.len() as u64);
        for (id, v) in &self.vertices {
            h.update_str(&id.0);
            h.update_u32(v.role.tag());
            h.update_str(&v.label);
            h.update_str(&v.payload);
        }
        h.update_u64(self.edges.len() as u64);
        for e in &self.edges {
            h.update_str(&e.from.0);
            h.update_str(&e.to.0);
            h.update_u32(e.role.tag());
            h.update_u32(e.order_index);
        }
        h.update_u64(self.assertions.len() as u64);
        for (k, a) in &self.assertions {
            h.update_str(k);
            h.update_digest(&assertion_digest(a));
        }
        h.update_u64(self.constraints.len() as u64);
        for (k, c) in &self.constraints {
            h.update_str(k);
            h.update_digest(&constraint_digest(c));
        }
        h.finish()
    }
}

pub(crate) fn assertion_digest(a: &Assertion) -> ContentDigest {
    let mut h = CanonicalHasher::new("leonardo.assertion", CANONICAL_ENCODING_VERSION);
    h.update_str(&a.target.0);
    h.update_str(&a.predicate);
    h.update_str(&a.scope);
    h.update_u64(a.support_groups.len() as u64);
    for g in &a.support_groups {
        h.update_u64(g.len() as u64);
        for n in g {
            h.update_str(&n.0);
        }
    }
    h.finish()
}

pub(crate) fn constraint_digest(c: &ConstraintSpec) -> ContentDigest {
    let mut h = CanonicalHasher::new("leonardo.constraint", CANONICAL_ENCODING_VERSION);
    h.update_u32(match c.kind {
        ConstraintKind::BooleanClause => 0,
        ConstraintKind::ExactlyOne => 1,
        ConstraintKind::ResourceCap => 2,
        ConstraintKind::VersionPin => 3,
    });
    h.update_u64(c.involved_nodes.len() as u64);
    for n in &c.involved_nodes {
        h.update_str(&n.0);
    }
    match c.bound {
        None => h.update_bool(false),
        Some(b) => {
            h.update_bool(true);
            h.update_i64(b);
        }
    }
    h.update_str(&c.expr);
    h.finish()
}
