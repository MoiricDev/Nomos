use super::{ClusterTopology, ResourceKind};
use alloc::string::String;
use alloc::vec::Vec;
use petgraph::algo::is_cyclic_directed;
use thiserror::Error;

pub const MONTHLY_BUDGET_LIMIT_CENTS: u32 = 4000;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TopologyInvariantError {
    #[error("topology graph contains a dependency cycle")]
    CyclicTopology,

    #[error("missing metadata for resource {0}")]
    MissingMeta(String),

    #[error("node-agent-harness must not have external IPv6 connectivity")]
    AgentHarnessHasExternalIpv6,

    #[error("node-agent-harness must not hold LLM secrets")]
    AgentHarnessAllowsLlmSecrets,

    #[error("sa-agent-harness must have zero IAM roles, found {0:?}")]
    AgentHarnessHasIamRoles(Vec<&'static str>),

    #[error("node-observability must not hold LLM secrets")]
    ObservabilityAllowsLlmSecrets,

    #[error("sa-node-observability must have zero broad IAM roles, found {0:?}")]
    ObservabilityHasIamRoles(Vec<&'static str>),

    #[error("only node-ctrl may expose external IPv6, found {0:?}")]
    UnexpectedExternalIpv6Nodes(Vec<String>),

    #[error("node-ctrl must be present and own the external IPv6 ingress")]
    MissingCtrlIngress,

    #[error("estimated monthly cost {actual_cents} cents exceeds budget limit {limit_cents} cents")]
    BudgetExceeded { actual_cents: u32, limit_cents: u32 },
}

/// Enforces all structural, security, and cost invariants on a [`ClusterTopology`].
pub fn verify_topology_invariants(
    topology: &ClusterTopology,
) -> Result<(), TopologyInvariantError> {
    if is_cyclic_directed(&topology.graph) {
        return Err(TopologyInvariantError::CyclicTopology);
    }

    let mut ext_ipv6_vms = Vec::new();
    let mut saw_ctrl = false;

    for idx in topology.graph.node_indices() {
        let urn = &topology.graph[idx].urn;
        let meta = topology
            .specs
            .get(urn)
            .ok_or_else(|| TopologyInvariantError::MissingMeta(urn.clone()))?;

        if urn == "gcp.vm/node-agent-harness" {
            if meta.external_ipv6 {
                return Err(TopologyInvariantError::AgentHarnessHasExternalIpv6);
            }
            if meta.allow_llm_secrets {
                return Err(TopologyInvariantError::AgentHarnessAllowsLlmSecrets);
            }
        }

        if urn == "gcp.sa/sa-agent-harness" && !meta.iam_roles.is_empty() {
            return Err(TopologyInvariantError::AgentHarnessHasIamRoles(
                meta.iam_roles.clone(),
            ));
        }

        if urn == "gcp.vm/node-observability" && meta.allow_llm_secrets {
            return Err(TopologyInvariantError::ObservabilityAllowsLlmSecrets);
        }

        if urn == "gcp.sa/sa-node-observability" && !meta.iam_roles.is_empty() {
            return Err(TopologyInvariantError::ObservabilityHasIamRoles(
                meta.iam_roles.clone(),
            ));
        }

        if meta.kind == ResourceKind::ComputeInstance && meta.external_ipv6 {
            if urn == "gcp.vm/node-ctrl" {
                saw_ctrl = true;
            }
            ext_ipv6_vms.push(urn.clone());
        }
    }

    if !saw_ctrl {
        return Err(TopologyInvariantError::MissingCtrlIngress);
    }
    if ext_ipv6_vms.len() != 1 || ext_ipv6_vms[0] != "gcp.vm/node-ctrl" {
        return Err(TopologyInvariantError::UnexpectedExternalIpv6Nodes(
            ext_ipv6_vms,
        ));
    }

    if topology.total_monthly_cents >= MONTHLY_BUDGET_LIMIT_CENTS {
        return Err(TopologyInvariantError::BudgetExceeded {
            actual_cents: topology.total_monthly_cents,
            limit_cents: MONTHLY_BUDGET_LIMIT_CENTS,
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topology::{ResourceMeta, build_green_infra_topology, render_dot, render_plan};
    use crate::types::ResourceNode;

    #[test]
    fn moiric_topology_passes_all_invariants_and_budget() {
        let topo = build_green_infra_topology("moiric").unwrap();
        assert_eq!(topo.total_monthly_cents, 3617);
        assert_eq!(topo.graph.node_count(), 26);
        assert!(verify_topology_invariants(&topo).is_ok());

        let plan = render_plan(&topo);
        assert!(plan.contains("$36.17/mo"));
        assert!(plan.contains("gcp.vm/node-ctrl"));
        assert!(plan.contains("gcp.vm/node-observability"));
        assert!(plan.contains("wg.peer/node-observability"));
        assert!(!plan.contains("gcp.vm/node-agent-harness"));
        assert!(!plan.contains("gcp.sa/sa-agent-harness"));

        let dot = render_dot(&topo);
        assert!(dot.starts_with("digraph green_infra {"));
        assert!(dot.contains("style=dashed"));
    }

    #[test]
    fn invariant_verifier_catches_agent_harness_external_ip_violation() {
        let mut topo = build_green_infra_topology("moiric").unwrap();
        topo.graph
            .add_node(ResourceNode::new("gcp.vm/node-agent-harness", [0u8; 32]));
        topo.specs.insert(
            "gcp.vm/node-agent-harness".into(),
            ResourceMeta {
                urn: "gcp.vm/node-agent-harness".into(),
                kind: ResourceKind::ComputeInstance,
                monthly_cents: 0,
                external_ipv6: true,
                allow_llm_secrets: false,
                iam_roles: Vec::new(),
                description: "synthetic agent-harness guard".into(),
            },
        );
        assert_eq!(
            verify_topology_invariants(&topo),
            Err(TopologyInvariantError::AgentHarnessHasExternalIpv6)
        );
    }

    #[test]
    fn invariant_verifier_catches_observability_llm_secret_violation() {
        let mut topo = build_green_infra_topology("moiric").unwrap();
        topo.specs
            .get_mut("gcp.vm/node-observability")
            .unwrap()
            .allow_llm_secrets = true;
        assert_eq!(
            verify_topology_invariants(&topo),
            Err(TopologyInvariantError::ObservabilityAllowsLlmSecrets)
        );
    }
}
