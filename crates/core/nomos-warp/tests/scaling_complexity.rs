//! Deterministic scaling tests for Warp graph compilation, topological
//! ordering, and frontier evaluation (`docs/formal/complexity-evidence.md`).
//!
//! Uses `stats_alloc` allocation counts and allocated bytes across doubling
//! DAG sizes `s = 64, 128, 256, 512`. Wall-clock time is never used.

use std::alloc::System;
use std::collections::{BTreeMap, BTreeSet};

use nomos_core::resource::{ResourceKey, ResourcePath};
use nomos_warp::frontier::{Progress, frontier};
use nomos_warp::graph::{Edge, EdgeKind, Graph, Vertex};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn build_dag(size: usize) -> (Vec<Vertex>, Vec<Edge>) {
    let mut vertices = Vec::with_capacity(size);
    let mut edges = Vec::with_capacity(size.saturating_mul(2));
    let keys: Vec<ResourceKey> = (0..size)
        .map(|i| {
            let path = format!("/v/{i:04}");
            ResourceKey::File(ResourcePath::new(&path).expect("valid resource path"))
        })
        .collect();

    for (i, key) in keys.iter().enumerate() {
        let vertex = if i % 3 == 0 {
            Vertex::varying(key.clone(), BTreeSet::new())
        } else {
            Vertex::action(key.clone(), BTreeSet::new())
        };
        vertices.push(vertex);
        if i >= 1 {
            edges.push(Edge::new(
                keys[i - 1].clone(),
                key.clone(),
                EdgeKind::Requires,
            ));
        }
        if i >= 2 {
            let kind = if i % 2 == 0 {
                EdgeKind::OnChange
            } else {
                EdgeKind::After
            };
            edges.push(Edge::new(keys[i - 2].clone(), key.clone(), kind));
        }
    }
    (vertices, edges)
}

#[derive(Debug, Clone, Copy)]
struct Measurement {
    size: usize,
    compile_allocs: usize,
    compile_bytes: usize,
    frontier_allocs: usize,
    frontier_bytes: usize,
}

fn measure_size(size: usize) -> Measurement {
    let (vertices, edges) = build_dag(size);
    let progress: BTreeMap<ResourceKey, Progress> = BTreeMap::new();

    let compile_reg = Region::new(GLOBAL);
    let graph = Graph::compile(vertices, edges).expect("DAG compiles");
    let compile_stats = compile_reg.change();
    assert_eq!(graph.order().len(), size);

    let frontier_reg = Region::new(GLOBAL);
    let f = frontier(&graph, &progress);
    let frontier_stats = frontier_reg.change();
    assert_eq!(f.resolutions().len(), size);

    Measurement {
        size,
        compile_allocs: compile_stats.allocations,
        compile_bytes: compile_stats.bytes_allocated,
        frontier_allocs: frontier_stats.allocations,
        frontier_bytes: frontier_stats.bytes_allocated,
    }
}

#[test]
fn compile_order_and_frontier_scale_linearly_across_doubling_dags() {
    let sizes = [64usize, 128, 256, 512];
    let measurements: Vec<Measurement> = sizes.iter().copied().map(measure_size).collect();

    for m in &measurements {
        eprintln!(
            "size={} compile_allocs={} compile_bytes={} frontier_allocs={} frontier_bytes={}",
            m.size, m.compile_allocs, m.compile_bytes, m.frontier_allocs, m.frontier_bytes
        );
        // Zero per-vertex Vec allocations in frontier: total allocations stay
        // bounded by 2 * |V| (one ResourceKey string clone per pending vertex
        // in `resolutions` plus BTreeMap/Vec growth).
        assert!(
            m.frontier_allocs <= m.size * 2,
            "frontier allocated {} times for {} vertices; expected <= {}",
            m.frontier_allocs,
            m.size,
            m.size * 2
        );
    }

    // Doubling size s -> 2s must keep allocation and byte ratios within 2.5x
    // (O(|V| log |V| + |E|) / O(|V| + |E|), ruling out O(|V| * |E|) quadratic growth
    // which would exhibit ~4x growth per doubling).
    for pair in measurements.windows(2) {
        let prev = pair[0];
        let next = pair[1];
        let compile_alloc_ratio = next.compile_allocs as f64 / prev.compile_allocs as f64;
        let compile_byte_ratio = next.compile_bytes as f64 / prev.compile_bytes as f64;
        let frontier_alloc_ratio = next.frontier_allocs as f64 / prev.frontier_allocs as f64;
        let frontier_byte_ratio = next.frontier_bytes as f64 / prev.frontier_bytes as f64;

        assert!(
            compile_alloc_ratio <= 2.5,
            "compile_alloc_ratio {}->{} = {:.3} exceeded 2.5",
            prev.size,
            next.size,
            compile_alloc_ratio
        );
        assert!(
            compile_byte_ratio <= 2.5,
            "compile_byte_ratio {}->{} = {:.3} exceeded 2.5",
            prev.size,
            next.size,
            compile_byte_ratio
        );
        assert!(
            frontier_alloc_ratio <= 2.5,
            "frontier_alloc_ratio {}->{} = {:.3} exceeded 2.5",
            prev.size,
            next.size,
            frontier_alloc_ratio
        );
        assert!(
            frontier_byte_ratio <= 2.5,
            "frontier_byte_ratio {}->{} = {:.3} exceeded 2.5",
            prev.size,
            next.size,
            frontier_byte_ratio
        );
    }
}
