use crate::{BenchRow, measure, read_proc_mem_kib};
use fabric_telemetry::{FabricClient, fabric_to_diagram, mock_fabric_bundle};
use infra_ui::palette::rank_palette_entries;
use infra_ui::scene_adapter::snapshot_to_diagram;
use infra_ui::sim_live::SimLiveHarness;
use infra_ui::simulator::SimulationEngine;
use infra_ui::tokens::ThemeMode;
use infra_ui::view_graph_hit::{CachedHitIndex, GraphCamera};
use iso_diagram::assets::emit_asset;
use iso_diagram::catalog;
use iso_diagram::layout::compile_layout;
use iso_diagram::model::ThemePreset;
use iso_diagram::svg::render_layout_svg;
use std::hint::black_box;
use std::time::Instant;

pub fn bench_iso() -> Vec<BenchRow> {
    let sim = SimulationEngine::new("moiric").unwrap();
    let moiric_snap = sim.to_snapshot();
    let moiric_diag = snapshot_to_diagram(&moiric_snap.targets, "moiric", ThemeMode::WarmPaper);
    let campus = catalog::campus_ha();
    let pay = catalog::payment_gateway();
    let live_host = fabric_to_diagram(&mock_fabric_bundle());

    let mut rows = Vec::new();
    for (cname, sname, diag) in [
        (
            "iso::compile moiric (28n)",
            "iso::svg moiric (28n)",
            moiric_diag,
        ),
        (
            "iso::compile campus-ha (19n)",
            "iso::svg campus-ha (19n)",
            campus,
        ),
        (
            "iso::compile payment-gw (7n)",
            "iso::svg payment-gw (7n)",
            pay,
        ),
        (
            "iso::compile live-host (11n)",
            "iso::svg live-host (11n)",
            live_host,
        ),
    ] {
        let mut compiled = compile_layout(&diag);
        let rc = measure(cname, 20, 300, |_| {
            compiled = compile_layout(&diag);
            black_box(compiled.nodes.len());
        })
        .with_notes(format!(
            "{} nodes, {} edges, {} zones",
            compiled.nodes.len(),
            compiled.edges.len(),
            compiled.zones.len()
        ));

        let mut svg_len = 0usize;
        let rs = measure(sname, 20, 300, |_| {
            let s = render_layout_svg(&compiled, ThemePreset::WarmPaper, 1440.0, 900.0);
            svg_len = s.len();
            black_box(svg_len);
        })
        .with_notes(format!("{:.1} KiB SVG output", svg_len as f64 / 1024.0));
        rows.push(rc);
        rows.push(rs);
    }
    rows
}

pub fn bench_ui() -> Vec<BenchRow> {
    let mut sim = SimulationEngine::new("moiric").unwrap();
    for _ in 0..80 {
        sim.tick(33);
    }
    let r_tick = measure("ui::sim.tick(33) (28n)", 50, 500, |_| sim.tick(33))
        .with_notes(format!("{} pulses active", sim.pulses.len()));

    let mut snap = sim.to_snapshot();
    let r_snap = measure("ui::sim.to_snapshot() (28n)", 50, 500, |_| {
        snap = sim.to_snapshot();
        black_box(snap.targets.len());
    })
    .with_notes(format!("{} targets cloned", snap.targets.len()));

    let pre_frame_ns = r_tick.mean_ns + r_snap.mean_ns;
    let r_iso = measure("ui::snap_to_diag+compile (28n)", 50, 500, |_| {
        let d = snapshot_to_diagram(&snap.targets, "moiric", ThemeMode::WarmPaper);
        let c = compile_layout(&d);
        black_box(c.nodes.len());
    });
    let total_ns = pre_frame_ns + r_iso.mean_ns;
    let r_iso = r_iso.with_notes(format!(
        "total per-tick pre-GPU={:.2}ms ({:.1}% of 33.3ms)",
        total_ns as f64 / 1e6,
        (total_ns as f64 / 33_333_333.0) * 100.0
    ));

    let r_pal = measure("ui::palette fuzzy search", 100, 2_000, |_| {
        black_box(rank_palette_entries(&snap.targets, "observ").len());
    })
    .with_notes("nucleo-matcher rank (50 entries)");

    let diag_moiric = snapshot_to_diagram(&snap.targets, "moiric", ThemeMode::WarmPaper);
    let compiled_moiric = compile_layout(&diag_moiric);
    let rot_cam = GraphCamera {
        yaw: 135.0f32.to_radians(),
        pitch: 0.52,
        ..Default::default()
    };
    let mut hit_idx =
        CachedHitIndex::build_for_viewport(1, &compiled_moiric, 1024.0, 640.0, rot_cam);
    let r_hit_build = measure("ui::CachedHitIndex::build (26n)", 20, 400, |_| {
        hit_idx = CachedHitIndex::build_for_viewport(1, &compiled_moiric, 1024.0, 640.0, rot_cam);
        black_box(hit_idx.hit_test_xy(0.0, 0.0));
    })
    .with_notes("yaw=135deg convex hull spatial index");

    let ctrl_node = compiled_moiric.nodes.first().expect("node exists");
    let pt = hit_idx
        .projector()
        .project(ctrl_node.u, ctrl_node.v, ctrl_node.height_z * 0.45);
    let r_hit_probe = measure("ui::CachedHitIndex::hit_test", 100, 2_000, |_| {
        black_box(hit_idx.hit_test_xy(pt.x, pt.y));
    })
    .with_notes("O(N) AABB + convex hull hover test");

    let proj_rot = *hit_idx.projector();
    let mut prim_total = 0usize;
    let r_emit = measure("ui::emit_asset rotated 135 (26n)", 20, 400, |_| {
        let mut count = 0usize;
        for n in &compiled_moiric.nodes {
            count += emit_asset(n.spec.asset, n.u, n.v, &proj_rot).len();
        }
        prim_total = count;
        black_box(count);
    })
    .with_notes(format!("{prim_total} prims + 3-layer grounded sun shadows"));

    vec![
        r_tick,
        r_snap,
        r_iso,
        r_pal,
        r_hit_build,
        r_hit_probe,
        r_emit,
    ]
}

pub async fn bench_live() -> Vec<BenchRow> {
    let mut rows = Vec::new();
    let fc = FabricClient::detect(None);
    if fc.is_available() {
        let t0 = Instant::now();
        let b0 = fc.collect().await;
        let cold_ns = t0.elapsed().as_nanos() as u64;
        let online = b0.online;
        let mut times = Vec::with_capacity(3);
        for _ in 0..3 {
            let s0 = Instant::now();
            let b = fc.collect().await;
            times.push(s0.elapsed().as_nanos() as u64);
            black_box(b.online);
        }
        times.sort_unstable();
        let mean_ns = times.iter().sum::<u64>() / 3;
        let (rss_kib, _) = read_proc_mem_kib();
        rows.push(BenchRow {
            name: "live::FabricClient::collect (5x)",
            iters: 3,
            min_ns: times[0],
            p50_ns: times[1],
            p95_ns: times[2],
            mean_ns,
            notes: format!(
                "online={online}, 1st={:.1}ms, 5 parallel subprocesses",
                cold_ns as f64 / 1e6
            ),
            rss_mib: rss_kib as f64 / 1024.0,
        });

        let q0 = Instant::now();
        let pts = fc.query_mem_history().await;
        let qdt = q0.elapsed().as_nanos() as u64;
        let (rss_kib, _) = read_proc_mem_kib();
        rows.push(BenchRow {
            name: "live::fabric DataFusion query",
            iters: 1,
            min_ns: qdt,
            p50_ns: qdt,
            p95_ns: qdt,
            mean_ns: qdt,
            notes: format!("{} points (5m mem.available)", pts.len()),
            rss_mib: rss_kib as f64 / 1024.0,
        });
    }

    let harness = SimLiveHarness::default();
    let mut first_ms = 0u64;
    let mut times = Vec::with_capacity(2);
    for i in 0..3 {
        let t0 = Instant::now();
        let rep = harness
            .run_live_proof()
            .await
            .expect("live IPv6+bwrap proof");
        let dt = t0.elapsed().as_nanos() as u64;
        assert!(
            rep.bwrap_ok
                && rep.lease_401_ok
                && rep.drive_list_calls == 0
                && rep.obs_canonical_lag == 0
        );
        if i == 0 {
            first_ms = dt / 1_000_000;
        } else {
            times.push(dt);
        }
    }
    let _ = std::fs::remove_dir_all(
        std::env::temp_dir().join(format!("green-infra-sim-{}", std::process::id())),
    );
    times.sort_unstable();
    let warm_mean = times.iter().sum::<u64>() / times.len().max(1) as u64;
    let (rss_kib, _) = read_proc_mem_kib();
    rows.push(BenchRow {
        name: "live::SimLiveHarness 4n+bwrap",
        iters: 2,
        min_ns: times[0],
        p50_ns: warm_mean,
        p95_ns: *times.last().unwrap_or(&warm_mean),
        mean_ns: warm_mean,
        notes: format!("cold spawn+proof={first_ms}ms | warm=[::1]+bwrap+custody"),
        rss_mib: rss_kib as f64 / 1024.0,
    });
    rows
}
