use super::{ClusterTopology, MONTHLY_BUDGET_LIMIT_CENTS};
use crate::types::EdgeKind;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;
use petgraph::Direction;
use petgraph::algo::toposort;
use petgraph::visit::{EdgeRef, IntoEdgeReferences};

/// Renders the deterministic topological apply plan and monthly cost summary.
pub fn render_plan(topology: &ClusterTopology) -> String {
    let mut out = String::new();
    let order = toposort(&topology.graph, None).expect("topology verified acyclic");

    let _ = writeln!(
        out,
        "green-infra topological apply plan (project: {}, nodes: {}, edges: {})",
        topology.project_id,
        topology.graph.node_count(),
        topology.graph.edge_count()
    );
    let _ = writeln!(
        out,
        "----------------------------------------------------------------"
    );
    for (step, idx) in order.iter().enumerate() {
        let node = &topology.graph[*idx];
        let meta = &topology.specs[&node.urn];
        let deps: Vec<&str> = topology
            .graph
            .neighbors_directed(*idx, Direction::Incoming)
            .map(|p| topology.graph[p].urn.as_str())
            .collect();
        let _ = writeln!(
            out,
            "{:2}. [{:<17}] {:<36} ${:>2}.{:02}/mo",
            step + 1,
            meta.kind.label(),
            node.urn,
            meta.monthly_cents / 100,
            meta.monthly_cents % 100
        );
        if !deps.is_empty() {
            let _ = writeln!(out, "      after: {}", deps.join(", "));
        }
    }
    let _ = writeln!(
        out,
        "----------------------------------------------------------------"
    );
    let _ = writeln!(
        out,
        "Estimated monthly GCP spend: ${}.{:02}/mo (limit < ${}.{:02}/mo)",
        topology.total_monthly_cents / 100,
        topology.total_monthly_cents % 100,
        MONTHLY_BUDGET_LIMIT_CENTS / 100,
        MONTHLY_BUDGET_LIMIT_CENTS % 100
    );
    out
}

/// Renders the topology DAG in Graphviz DOT format.
pub fn render_dot(topology: &ClusterTopology) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "digraph green_infra {{");
    let _ = writeln!(out, "  rankdir=LR;");
    for idx in topology.graph.node_indices() {
        let node = &topology.graph[idx];
        let meta = &topology.specs[&node.urn];
        let _ = writeln!(
            out,
            "  n{} [label=\"{}\\n({})\"];",
            idx.index(),
            node.urn,
            meta.kind.label()
        );
    }
    for edge in topology.graph.edge_references() {
        let style = match edge.weight() {
            EdgeKind::HardDependency => "solid",
            EdgeKind::OutputBinding => "dashed",
        };
        let _ = writeln!(
            out,
            "  n{} -> n{} [style={}];",
            edge.source().index(),
            edge.target().index(),
            style
        );
    }
    let _ = writeln!(out, "}}");
    out
}
