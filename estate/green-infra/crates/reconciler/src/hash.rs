use crate::types::{EdgeKind, Generation, Operation, ResourceNode, ResourceState};
use alloc::vec::Vec;
use petgraph::Direction;
use petgraph::stable_graph::{NodeIndex, StableDiGraph};
use petgraph::visit::EdgeRef;

/// Computes `BLAKE3(urn || base_spec_hash || sorted_output_parent_checksums)`.
pub fn compute_effective_hash(
    urn: &str,
    base_spec_hash: &[u8; 32],
    sorted_output_parents: &[(&str, [u8; 32])],
) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"green-infra.effective-spec.v1");
    hasher.update(&(urn.len() as u64).to_le_bytes());
    hasher.update(urn.as_bytes());
    hasher.update(base_spec_hash);
    for (parent_urn, checksum) in sorted_output_parents {
        hasher.update(&(parent_urn.len() as u64).to_le_bytes());
        hasher.update(parent_urn.as_bytes());
        hasher.update(checksum);
    }
    *hasher.finalize().as_bytes()
}

pub(crate) fn compute_node_effective_hash(
    graph: &StableDiGraph<ResourceNode, EdgeKind>,
    idx: NodeIndex,
) -> [u8; 32] {
    let mut parent_outputs: Vec<(&str, [u8; 32])> = Vec::new();
    for edge in graph.edges_directed(idx, Direction::Incoming) {
        if matches!(edge.weight(), EdgeKind::OutputBinding) {
            let parent = &graph[edge.source()];
            if let ResourceState::Converged { checksum, .. } = parent.state {
                parent_outputs.push((parent.urn.as_str(), checksum));
            }
        }
    }
    parent_outputs.sort_unstable_by(|a, b| a.0.cmp(b.0));

    let node = &graph[idx];
    compute_effective_hash(&node.urn, &node.base_spec_hash, &parent_outputs)
}

/// Computes `BLAKE3(urn || effective_spec_hash || op || generation)`.
pub fn compute_idempotency_key(
    urn: &str,
    effective_spec_hash: &[u8; 32],
    op: Operation,
    generation: Generation,
) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"green-infra.idempotency.v1");
    hasher.update(&(urn.len() as u64).to_le_bytes());
    hasher.update(urn.as_bytes());
    hasher.update(effective_spec_hash);
    let op_tag = match op {
        Operation::Create => 1u8,
        Operation::Update => 2u8,
        Operation::Delete => 3u8,
        Operation::Inspect => 4u8,
    };
    hasher.update(&[op_tag]);
    hasher.update(&generation.0.to_le_bytes());
    *hasher.finalize().as_bytes()
}

pub(crate) fn backoff_ms(exponent: u32) -> u64 {
    100u64.saturating_mul(1u64 << exponent.min(10))
}
