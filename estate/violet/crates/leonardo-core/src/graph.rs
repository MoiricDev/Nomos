//! Typed Canonical State Graph `G_t = (V_t, E_t, A_t, C_t)` and hash-consed DAG normalization.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher, ContentDigest};
use crate::graph_hash::{assertion_digest, constraint_digest};

/// Stable node identifier inside `G_t`.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct NodeId(pub String);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeRole {
    SpecRoot,
    SourceFact,
    Variable,
    AndGroup,
    OrGroup,
    ConstraintOp,
    ResourceCap,
    ChoiceOption,
    Claim,
}

impl NodeRole {
    pub const fn is_commutative(self) -> bool {
        matches!(self, Self::AndGroup | Self::OrGroup)
    }

    pub(crate) const fn tag(self) -> u32 {
        match self {
            Self::SpecRoot => 0,
            Self::SourceFact => 1,
            Self::Variable => 2,
            Self::AndGroup => 3,
            Self::OrGroup => 4,
            Self::ConstraintOp => 5,
            Self::ResourceCap => 6,
            Self::ChoiceOption => 7,
            Self::Claim => 8,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct StateVertex {
    pub role: NodeRole,
    pub label: String,
    pub payload: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeRole {
    DependsOn,
    Supports,
    Constrains,
    Refines,
}

impl EdgeRole {
    pub(crate) const fn tag(self) -> u32 {
        match self {
            Self::DependsOn => 0,
            Self::Supports => 1,
            Self::Constrains => 2,
            Self::Refines => 3,
        }
    }
}

/// Directed edge where `from` is a dependency/input into `to`.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct StateEdge {
    pub from: NodeId,
    pub to: NodeId,
    pub role: EdgeRole,
    pub order_index: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct Assertion {
    pub target: NodeId,
    pub predicate: String,
    pub scope: String,
    pub support_groups: Vec<Vec<NodeId>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintKind {
    BooleanClause,
    ExactlyOne,
    ResourceCap,
    VersionPin,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct ConstraintSpec {
    pub kind: ConstraintKind,
    pub involved_nodes: Vec<NodeId>,
    pub bound: Option<i64>,
    pub expr: String,
}

/// Canonical State Graph `G_t = (V_t, E_t, A_t, C_t)`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CanonicalStateGraph {
    pub vertices: BTreeMap<NodeId, StateVertex>,
    pub edges: BTreeSet<StateEdge>,
    pub assertions: BTreeMap<String, Assertion>,
    pub constraints: BTreeMap<String, ConstraintSpec>,
}

impl CanonicalStateGraph {
    /// Normalize an acyclic DAG directly without `egg` via bottom-up hash-consing.
    ///
    /// Commutative children (`AndGroup`/`OrGroup`) are sorted by structural digest,
    /// isomorphic sub-DAGs collapse to a single canonical representative, and vertices
    /// are deterministically re-indexed from `(topo_depth, structural_digest)`.
    pub fn normalize(&self) -> Result<Self, String> {
        let mut incoming: BTreeMap<&NodeId, Vec<&StateEdge>> = BTreeMap::new();
        let mut outgoing: BTreeMap<&NodeId, Vec<&NodeId>> = BTreeMap::new();
        let mut indegree: BTreeMap<&NodeId, usize> = BTreeMap::new();
        for id in self.vertices.keys() {
            incoming.insert(id, Vec::new());
            outgoing.insert(id, Vec::new());
            indegree.insert(id, 0);
        }
        for edge in &self.edges {
            if !self.vertices.contains_key(&edge.from) || !self.vertices.contains_key(&edge.to) {
                return Err("edge references unknown vertex".into());
            }
            incoming.get_mut(&edge.to).unwrap().push(edge);
            outgoing.get_mut(&edge.from).unwrap().push(&edge.to);
            *indegree.get_mut(&edge.to).unwrap() += 1;
        }

        let mut ready: VecDeque<&NodeId> = indegree
            .iter()
            .filter_map(|(&id, &deg)| (deg == 0).then_some(id))
            .collect();
        let mut order: Vec<&NodeId> = Vec::with_capacity(self.vertices.len());
        let mut depth: BTreeMap<&NodeId, u32> = BTreeMap::new();
        while let Some(id) = ready.pop_front() {
            order.push(id);
            let d = incoming[id]
                .iter()
                .map(|e| depth[&e.from] + 1)
                .max()
                .unwrap_or(0);
            depth.insert(id, d);
            for &next in &outgoing[id] {
                let deg = indegree.get_mut(next).unwrap();
                *deg -= 1;
                if *deg == 0 {
                    ready.push_back(next);
                }
            }
        }
        if order.len() != self.vertices.len() {
            return Err("state graph contains a cycle".into());
        }

        let mut structural: BTreeMap<&NodeId, ContentDigest> = BTreeMap::new();
        for &id in &order {
            let v = &self.vertices[id];
            let mut kids: Vec<(ContentDigest, u32, u32)> = incoming[id]
                .iter()
                .map(|e| {
                    let ord = if v.role.is_commutative() { 0 } else { e.order_index };
                    (structural[&e.from], e.role.tag(), ord)
                })
                .collect();
            if v.role.is_commutative() {
                kids.sort();
                kids.dedup();
            } else {
                kids.sort_by_key(|k| (k.2, k.1, k.0));
            }
            let mut h = CanonicalHasher::new("leonardo.dag_node", CANONICAL_ENCODING_VERSION);
            h.update_u32(v.role.tag());
            h.update_str(&v.label);
            h.update_str(&v.payload);
            h.update_u64(kids.len() as u64);
            for (cd, rtag, ord) in kids {
                h.update_digest(&cd);
                h.update_u32(rtag);
                h.update_u32(ord);
            }
            structural.insert(id, h.finish());
        }

        let mut reps: BTreeMap<ContentDigest, (u32, &NodeId)> = BTreeMap::new();
        for &id in &order {
            let d = structural[id];
            let dep = depth[id];
            reps.entry(d).or_insert((dep, id));
        }
        let mut canon_list: Vec<(u32, ContentDigest, &NodeId)> =
            reps.into_iter().map(|(dig, (dep, id))| (dep, dig, id)).collect();
        canon_list.sort();

        let mut digest_to_new: BTreeMap<ContentDigest, NodeId> = BTreeMap::new();
        let mut vertices = BTreeMap::new();
        for (idx, (_dep, dig, old_id)) in canon_list.into_iter().enumerate() {
            let new_id = NodeId(format!("n{idx:06}"));
            digest_to_new.insert(dig, new_id.clone());
            vertices.insert(new_id, self.vertices[old_id].clone());
        }
        let map_id = |old: &NodeId| -> NodeId { digest_to_new[&structural[old]].clone() };

        let mut edges = BTreeSet::new();
        for e in &self.edges {
            let to = map_id(&e.to);
            let from = map_id(&e.from);
            let order_index = if vertices[&to].role.is_commutative() {
                0
            } else {
                e.order_index
            };
            edges.insert(StateEdge {
                from,
                to,
                role: e.role,
                order_index,
            });
        }

        let mut assertions = BTreeMap::new();
        for a in self.assertions.values() {
            let mut groups: Vec<Vec<NodeId>> = a
                .support_groups
                .iter()
                .map(|g| {
                    let mut mapped: Vec<NodeId> = g.iter().map(map_id).collect();
                    mapped.sort();
                    mapped.dedup();
                    mapped
                })
                .collect();
            groups.sort();
            groups.dedup();
            let mapped = Assertion {
                target: map_id(&a.target),
                predicate: a.predicate.clone(),
                scope: a.scope.clone(),
                support_groups: groups,
            };
            let key = assertion_digest(&mapped).to_hex();
            assertions.insert(key, mapped);
        }

        let mut constraints = BTreeMap::new();
        for c in self.constraints.values() {
            let mut nodes: Vec<NodeId> = c.involved_nodes.iter().map(map_id).collect();
            if matches!(c.kind, ConstraintKind::BooleanClause | ConstraintKind::ExactlyOne) {
                nodes.sort();
            }
            let mapped = ConstraintSpec {
                kind: c.kind,
                involved_nodes: nodes,
                bound: c.bound,
                expr: c.expr.clone(),
            };
            let key = constraint_digest(&mapped).to_hex();
            constraints.insert(key, mapped);
        }

        Ok(Self {
            vertices,
            edges,
            assertions,
            constraints,
        })
    }
}
