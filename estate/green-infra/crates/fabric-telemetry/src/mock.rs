//! Deterministic fixture bundle for `--mock` and headless UI floor tests.

use crate::schema::{
    FabricAgent, FabricBlame, FabricBlameEntry, FabricBundle, FabricCustody, FabricDoctor,
    FabricDoctorCheck, FabricDrift, FabricDriftFinding, FabricMemory, FabricMount, FabricPsi,
    FabricSelfHealth, FabricSlice, FabricSnapshot, FabricZram, PsiStat,
};
use std::collections::BTreeMap;

/// Builds a deterministic host telemetry snapshot matching `FabricO11y v0.1.0-alpha.2` shape.
pub fn mock_fabric_bundle() -> FabricBundle {
    let mut frontiers = BTreeMap::new();
    frontiers.insert("spindle-24aa5d6d19236cbf".to_string(), 130);

    let mut metric_series = Vec::with_capacity(16);
    for i in 0..16u64 {
        let avail_gib = 24.3 + ((i % 4) as f64) * 0.12 - (i as f64) * 0.02;
        metric_series.push((
            1_795_112_200_000 + i * 30_000,
            avail_gib * 1024.0 * 1024.0 * 1024.0,
        ));
    }

    FabricBundle {
        online: true,
        source_desc: "fabric@fedora-blade (mock)".into(),
        error: None,
        warnings: Vec::new(),
        snapshot: Some(FabricSnapshot {
            timestamp_unix_ms: 1_795_113_123_300,
            hostname: "fedora-blade".into(),
            psi: FabricPsi {
                cpu_some: PsiStat {
                    avg10: 9.08,
                    avg60: 12.2,
                    avg300: 12.97,
                    total_usec: 13_193_003_794,
                },
                io_some: PsiStat {
                    avg10: 0.78,
                    avg60: 0.91,
                    avg300: 0.62,
                    total_usec: 938_720_150,
                },
                ..FabricPsi::default()
            },
            memory: FabricMemory {
                mem_total_bytes: 33_489_129_472,
                mem_available_bytes: 26_103_709_696,
                swap_total_bytes: 8_589_930_496,
                swap_used_bytes: 3_795_132_416,
                zram: Some(FabricZram {
                    device: "zram0".into(),
                    orig_data_size_bytes: 3_515_707_392,
                    compr_data_size_bytes: 1_135_854_598,
                    mem_used_total_bytes: 1_178_206_208,
                    mem_limit_bytes: 0,
                    compression_ratio: 3.10,
                    same_pages: 25_366,
                    pages_compacted: 143_257,
                }),
            },
            mounts: vec![
                FabricMount {
                    mount_point: "/".into(),
                    fs_type: "btrfs".into(),
                    total_bytes: 509_315_383_296,
                    available_bytes: 286_151_041_024,
                    used_bytes: 214_501_269_504,
                    used_pct: 42.1,
                },
                FabricMount {
                    mount_point: "/data".into(),
                    fs_type: "ext4".into(),
                    total_bytes: 490_984_882_176,
                    available_bytes: 234_425_491_456,
                    used_bytes: 251_542_786_048,
                    used_pct: 51.2,
                },
            ],
            slices: vec![
                FabricSlice {
                    slice_name: "agent.slice".into(),
                    memory_current_bytes: 6_618_468_352,
                    pids_current: 213,
                    memory_high_events: 1024,
                    ..FabricSlice::default()
                },
                FabricSlice {
                    slice_name: "app.slice".into(),
                    memory_current_bytes: 5_762_764_800,
                    pids_current: 1336,
                    ..FabricSlice::default()
                },
                FabricSlice {
                    slice_name: "fabrico11y.slice".into(),
                    memory_current_bytes: 138_477_568,
                    pids_current: 10,
                    ..FabricSlice::default()
                },
            ],
            agents: vec![
                FabricAgent {
                    session_id: "app-antigravity".into(),
                    agent_name: "antigravity".into(),
                    slice: "app.slice".into(),
                    pids: vec![717718, 717719, 718011],
                    rss_bytes: 1_033_232_384,
                    ..FabricAgent::default()
                },
                FabricAgent {
                    session_id: "run-codex".into(),
                    agent_name: "codex".into(),
                    slice: "agent.slice".into(),
                    pids: vec![31290, 32046],
                    rss_bytes: 366_051_328,
                    write_bytes: 12_353_226_547,
                    ..FabricAgent::default()
                },
            ],
            self_health: FabricSelfHealth {
                pid: 16498,
                rss_bytes: 56_565_760,
                open_fds: 17,
                fabrico11y_slice_confined: true,
                ..FabricSelfHealth::default()
            },
            gpus: Vec::new(),
        }),
        custody: Some(FabricCustody {
            spindle_socket: "/run/user/1000/spindle/spindle.sock".into(),
            spindle_online: true,
            spindle_origin: Some("spindle-24aa5d6d19236cbf".into()),
            records: 130,
            highest_record_id: 130,
            canonical_through: 130,
            server_endpoint: Some("127.0.0.1:17440".into()),
            server_online: true,
            server_authority: Some("c3e6b0a3-4d3c-4977-860a-7297b1a5b2ae".into()),
            server_frontiers: frontiers,
            collector_spindle_watermark_id: Some(130),
            ..FabricCustody::default()
        }),
        blame_memory: Some(FabricBlame {
            resource: "memory".into(),
            total_observed: 8_670_560_256,
            unit_label: "bytes".into(),
            pressure_summary: "available=24894 MiB mem.some.avg10=0.00".into(),
            entries: vec![
                FabricBlameEntry {
                    rank: 1,
                    node_id: "pid:718011".into(),
                    label: "antigravity (pid 718011)".into(),
                    contribution_value: 601_333_760,
                    unit_label: "bytes".into(),
                    share_pct: 6.94,
                    slice: Some("app.slice".into()),
                    agent: Some("antigravity".into()),
                    ..FabricBlameEntry::default()
                },
                FabricBlameEntry {
                    rank: 2,
                    node_id: "pid:32046".into(),
                    label: "codex (pid 32046)".into(),
                    contribution_value: 366_051_328,
                    unit_label: "bytes".into(),
                    share_pct: 4.22,
                    slice: Some("agent.slice".into()),
                    agent: Some("codex".into()),
                    ..FabricBlameEntry::default()
                },
            ],
        }),
        drift: Some(FabricDrift {
            total_findings: 2,
            critical_count: 0,
            warn_count: 2,
            info_count: 0,
            findings: vec![FabricDriftFinding {
                pillar: "lineage".into(),
                severity: "warn".into(),
                target: "unit:app-antigravity.scope".into(),
                summary: "transient unit missing CollectMode=inactive-or-failed".into(),
                metric_value: 1.0,
                threshold_value: 0.0,
            }],
        }),
        doctor: Some(FabricDoctor {
            healthy: true,
            daemon_running: true,
            pid: Some(16498),
            rss_bytes: 56_565_760,
            rss_budget_bytes: 104_857_600,
            open_fds: 17,
            max_open_fds_budget: 64,
            tmp_files_created: 0,
            fabrico11y_slice_confined: true,
            data_dir: "/data/fabrico11y".into(),
            tmp_dir: "/data/tmp".into(),
            cgroup_path: "/user.slice/user-1000.slice/fabrico11y.slice".into(),
            dropped_events_total: 0,
            watchdog_shedding_threshold_bytes: 125_829_120,
            self_shedding_active: false,
            checks: vec![FabricDoctorCheck {
                name: "rss_budget".into(),
                passed: true,
                actual: "53 MiB".into(),
                threshold: "< 100 MiB".into(),
                detail: "resident set size within budget".into(),
            }],
        }),
        metric_series,
    }
}
