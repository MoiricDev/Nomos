#![forbid(unsafe_code)]

use fabric_telemetry::schema::{
    FabricAgent, FabricBlame, FabricBundle, FabricCustody, FabricDoctor, FabricDrift,
    FabricEnvelope, FabricLineage, FabricMemory, FabricMetricQuery, FabricMount, FabricPsi,
    FabricSelfHealth, FabricSlice, FabricSnapshot, custody_lag, format_bytes_iec, mem_used_pct,
};
use fabric_telemetry::{
    FabricClient, FabricQueryClient, fabric_to_diagram, fabric_to_diagram_themed,
    mock_fabric_bundle, parse_envelope,
};
use iso_diagram::layout::compile_layout;
use iso_diagram::model::{NodeStatus, ThemePreset};
use iso_diagram::projection::IsoProjector;
use iso_diagram::svg::render_layout_svg;
use std::collections::HashSet;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn assert_layout_and_svg_valid(bundle: &FabricBundle) {
    let diag = fabric_to_diagram(bundle);
    let slugs: HashSet<&str> = diag.nodes.iter().map(|n| n.slug.as_str()).collect();
    assert_eq!(
        slugs.len(),
        diag.nodes.len(),
        "duplicate node slug in fabric diagram"
    );

    let layout = compile_layout(&diag);
    for n in &layout.nodes {
        assert!(
            n.u.is_finite() && n.v.is_finite(),
            "non-finite node coordinates"
        );
    }
    for e in &layout.edges {
        for w in e.points.windows(2) {
            let du = (w[1].0 - w[0].0).abs();
            let dv = (w[1].1 - w[0].1).abs();
            assert!(
                (du < 1e-4) ^ (dv < 1e-4),
                "non-orthogonal segment in edge {:?}",
                e.id
            );
        }
    }

    let proj = IsoProjector::fit(&layout, 1280.0, 800.0, 26.0);
    assert!(proj.tile_w.is_finite() && proj.tile_w > 0.0);
    let svg = render_layout_svg(&layout, ThemePreset::WarmPaper, 1280.0, 800.0);
    assert!(svg.starts_with("<svg ") && svg.contains("</svg>"));
    assert!(!svg.contains("NaN"), "SVG contained NaN coordinates");
}

#[tokio::test]
async fn ram_backed_data_dir_rejection_surfaces_clean_offline_error() {
    let probe = FabricClient::detect(None);
    if !probe.is_available() {
        return;
    }
    let ram_client = FabricClient::detect(Some(PathBuf::from("/tmp/green-infra-fabric-ram-test")));
    let bundle = ram_client.collect().await;
    assert!(
        !bundle.online,
        "RAM-backed /tmp data-dir must fail self-preservation policy"
    );
    let err = bundle.error.expect("rejection reason should be captured");
    assert!(
        err.contains("RAM-backed") || err.contains("prohibited"),
        "unexpected error for /tmp data-dir: {err}"
    );
}

#[tokio::test]
async fn live_cli_full_bundle_schema_and_diagram_invariants() {
    let client = FabricClient::detect(None);
    if !client.is_available() {
        return;
    }
    let bundle = client.collect().await;
    if !bundle.online {
        return;
    }

    let snap = bundle.snapshot.as_ref().expect("live snapshot missing");
    assert!(!snap.hostname.is_empty());
    assert!(snap.memory.mem_total_bytes > 0);
    assert!(!snap.slices.is_empty());
    assert!(!snap.mounts.is_empty());

    let custody = bundle.custody.as_ref().expect("live custody missing");
    assert!(!custody.spindle_socket.is_empty());

    let doctor = bundle.doctor.as_ref().expect("live doctor missing");
    assert!(!doctor.checks.is_empty());
    assert!(doctor.rss_budget_bytes > 0);

    let blame = bundle
        .blame_memory
        .as_ref()
        .expect("live blame_memory missing");
    assert_eq!(blame.resource, "memory");
    assert!(!blame.entries.is_empty());

    let drift = bundle.drift.as_ref().expect("live drift missing");
    assert_eq!(
        drift.total_findings,
        drift.critical_count + drift.warn_count + drift.info_count
    );

    let history = client.query_mem_history().await;
    for &(ts, val) in &history {
        assert!(ts > 0 && val.is_finite() && val >= 0.0);
    }

    assert_layout_and_svg_valid(&bundle);
}

#[test]
fn degraded_custody_and_extreme_mount_states_compile_safely() {
    assert_eq!(format_bytes_iec(512), "512 B");
    assert_eq!(format_bytes_iec(4096), "4 KiB");
    assert_eq!(format_bytes_iec(16 * 1024 * 1024), "16 MiB");
    assert!((mem_used_pct(&FabricMemory::default())).abs() < 1e-6);

    let empty_snap_bundle = FabricBundle {
        online: false,
        source_desc: "offline".into(),
        custody: Some(FabricCustody {
            spindle_online: false,
            server_online: false,
            records: 50,
            highest_record_id: 50,
            canonical_through: 12,
            forwarding_error: Some("connection refused".into()),
            ..FabricCustody::default()
        }),
        ..FabricBundle::default()
    };
    assert_eq!(custody_lag(empty_snap_bundle.custody.as_ref().unwrap()), 38);
    assert_layout_and_svg_valid(&empty_snap_bundle);

    let stressed = FabricBundle {
        online: true,
        source_desc: "stress-node".into(),
        snapshot: Some(FabricSnapshot {
            hostname: "stress-node".into(),
            psi: FabricPsi::default(),
            memory: FabricMemory {
                mem_total_bytes: 1000,
                mem_available_bytes: 100,
                ..FabricMemory::default()
            },
            mounts: vec![
                FabricMount {
                    mount_point: "/".into(),
                    fs_type: "btrfs".into(),
                    used_pct: 95.0,
                    ..FabricMount::default()
                },
                FabricMount {
                    mount_point: "/data".into(),
                    fs_type: "ext4".into(),
                    used_pct: 84.0,
                    ..FabricMount::default()
                },
            ],
            slices: vec![
                FabricSlice {
                    slice_name: "agent.slice".into(),
                    memory_current_bytes: 900,
                    oom_events: 2,
                    ..FabricSlice::default()
                },
                FabricSlice {
                    slice_name: "app.slice".into(),
                    memory_current_bytes: 400,
                    memory_high_events: 5,
                    ..FabricSlice::default()
                },
            ],
            agents: vec![
                FabricAgent {
                    session_id: "s1".into(),
                    agent_name: "codex".into(),
                    slice: "agent.slice".into(),
                    pids: vec![1, 2],
                    rss_bytes: 300,
                    ..FabricAgent::default()
                },
                FabricAgent {
                    session_id: "s2".into(),
                    agent_name: "codex".into(),
                    slice: "app.slice".into(),
                    pids: vec![3],
                    rss_bytes: 100,
                    ..FabricAgent::default()
                },
            ],
            self_health: FabricSelfHealth {
                rss_bytes: 60_000_000,
                open_fds: 18,
                fabrico11y_slice_confined: false,
                ..FabricSelfHealth::default()
            },
            ..FabricSnapshot::default()
        }),
        doctor: Some(FabricDoctor {
            healthy: false,
            daemon_running: false,
            open_fds: 80,
            ..FabricDoctor::default()
        }),
        ..empty_snap_bundle
    };
    let diag = fabric_to_diagram(&stressed);
    assert!(
        diag.nodes
            .iter()
            .any(|n| n.slug == "slice_agent_slice" && n.status == NodeStatus::Failed)
    );
    assert!(
        diag.nodes
            .iter()
            .any(|n| n.slug == "slice_app_slice" && n.status == NodeStatus::Degraded)
    );
    assert!(
        diag.nodes
            .iter()
            .any(|n| n.slug == "mnt_root" && n.status == NodeStatus::Failed)
    );
    assert_layout_and_svg_valid(&stressed);
}

#[test]
fn envelope_deserializes_live_extended_fields_without_failing() {
    let snap: FabricEnvelope<FabricSnapshot> = serde_json::from_str(
        r#"{
            "schema_version":"fabric.cli.v1","generated_at_unix_ms":1,"command":"snapshot",
            "data":{
                "timestamp_unix_ms":2,"hostname":"h","processes":[{"pid":1}],"cgroups":[{}],
                "fs_churn":[{}],"units":[{}],"gpus":[{"name":"gpu0"}],
                "memory":{"mem_total_bytes":100,"mem_available_bytes":50,"zram":{"device":"zram0","same_pages":9,"pages_compacted":4,"compression_ratio":3.0}},
                "self_health":{"pid":1,"rss_bytes":10,"open_fds":5,"fabrico11y_slice_confined":true,"self_shedding_active":true}
            }
        }"#,
    ).unwrap();
    assert_eq!(snap.schema_version, "fabric.cli.v1");
    assert_eq!(snap.data.self_health.open_fds, 5);
    assert_eq!(snap.data.gpus.len(), 1);
    assert_eq!(snap.data.gpus[0].name.as_deref(), Some("gpu0"));
    let zram = snap.data.memory.zram.as_ref().expect("zram parsed");
    assert_eq!(zram.same_pages, 9);
    assert_eq!(zram.pages_compacted, 4);

    let blame: FabricEnvelope<FabricBlame> = serde_json::from_str(
        r#"{"schema_version":"fabric.cli.v1","command":"blame","data":{"resource":"memory","entries":[{"rank":1,"node_id":"pid:1","label":"x","target_path":"/data/tmp/foo","lineage_chain":["a"]}]}}"#,
    ).unwrap();
    assert_eq!(blame.data.entries.len(), 1);
    assert_eq!(
        blame.data.entries[0].target_path.as_deref(),
        Some("/data/tmp/foo")
    );

    let doc: FabricEnvelope<FabricDoctor> = serde_json::from_str(
        r#"{"schema_version":"fabric.cli.v1","command":"doctor","data":{"healthy":true,"daemon_running":true,"cgroup_path":"/fabrico11y.slice","tmp_dir":"/data/tmp","watchdog_shedding_threshold_bytes":200,"self_shedding_active":false,"checks":[{"name":"rss_budget","passed":true,"actual":"59 MiB","threshold":"< 100 MiB","detail":"ok"}]}}"#,
    ).unwrap();
    assert_eq!(doc.data.checks.len(), 1);
    assert_eq!(doc.data.watchdog_shedding_threshold_bytes, 200);
    assert_eq!(doc.data.cgroup_path, "/fabrico11y.slice");
    assert_eq!(doc.data.tmp_dir, "/data/tmp");

    let drift: FabricEnvelope<FabricDrift> = serde_json::from_str(
        r#"{"schema_version":"fabric.cli.v1","command":"drift","data":{"total_findings":1,"warn_count":1,"findings":[{"pillar":"lineage","severity":"warn","target":"u","summary":"s","metric_value":1.0,"threshold_value":0.0}]}}"#,
    ).unwrap();
    assert_eq!(drift.data.findings.len(), 1);

    let query: FabricEnvelope<FabricMetricQuery> = serde_json::from_str(
        r#"{"schema_version":"fabric.cli.v1","command":"query","data":{"domain":"metrics","row_count":1,"rows":[{"host":"h","name":"host.mem.available_bytes","timestamp_ms":10,"value":42.0,"pid":null,"labels_json":"{}"}]}}"#,
    ).unwrap();
    assert_eq!(query.data.rows.len(), 1);

    let lineage: FabricEnvelope<FabricLineage> = parse_envelope(
        br#"{"schema_version":"fabric.cli.v1","command":"lineage","data":{"target":"app.slice","matched_roots":["slice:app.slice"],"direction":"downstream","max_depth":2,"nodes":[{"id":"slice:app.slice","kind":"slice","label":"app.slice","metadata":{"severity":"warn"}}],"edges":[{"src":"slice:app.slice","dst":"unit:app.scope","kind":"controls","weight":1024.0,"note":"unit"}]}}"#,
    ).unwrap();
    assert_eq!(lineage.data.target, "app.slice");
    assert_eq!(lineage.data.nodes.len(), 1);
    assert_eq!(lineage.data.edges.len(), 1);
    assert_eq!(lineage.data.nodes[0].kind, "slice");
}

#[test]
fn schema_version_rejection_and_themed_degraded_custody_nodes() {
    let bad = br#"{"schema_version":"fabric.cli.v2","command":"snapshot","data":{"hostname":"h"}}"#;
    let err = parse_envelope::<FabricSnapshot>(bad).unwrap_err();
    assert!(
        err.contains("schema_version"),
        "expected schema_version error, got: {err}"
    );

    let mock = mock_fabric_bundle();
    let dark = fabric_to_diagram_themed(&mock, ThemePreset::ObsidianSlate);
    assert_eq!(dark.theme, ThemePreset::ObsidianSlate);

    let mut lagged = mock.clone();
    lagged.custody = Some(FabricCustody {
        spindle_online: true,
        records: 150,
        highest_record_id: 150,
        canonical_through: 140,
        forwarding_error: Some("receiver timeout".into()),
        server_online: true,
        server_endpoint: Some("127.0.0.1:17440".into()),
        server_error: Some("queue backpressure".into()),
        ..FabricCustody::default()
    });
    if let Some(doc) = &mut lagged.doctor {
        doc.self_shedding_active = true;
    }
    let diag = fabric_to_diagram_themed(&lagged, ThemePreset::ObsidianSlate);
    let spindle = diag.node(
        diag.find_node_by_slug("spindle_custody")
            .expect("spindle node"),
    );
    assert_eq!(spindle.status, NodeStatus::Degraded);
    assert!(
        spindle
            .subtitle
            .as_deref()
            .is_some_and(|s| s.contains("lag 10"))
    );

    let server = diag.node(
        diag.find_node_by_slug("fabric_server")
            .expect("server node"),
    );
    assert_eq!(server.status, NodeStatus::Degraded);
    assert!(
        server
            .subtitle
            .as_deref()
            .is_some_and(|s| s.contains("queue backpressure"))
    );

    let daemon = diag.node(
        diag.find_node_by_slug("fabric_daemon")
            .expect("daemon node"),
    );
    assert_eq!(daemon.status, NodeStatus::Degraded);
    assert!(
        daemon
            .subtitle
            .as_deref()
            .is_some_and(|s| s.contains("shedding"))
    );

    let mut failed_spindle = lagged;
    failed_spindle.custody.as_mut().unwrap().spindle_error = Some("socket refused".into());
    let fdiag = fabric_to_diagram(&failed_spindle);
    let fspindle = fdiag.node(fdiag.find_node_by_slug("spindle_custody").unwrap());
    assert_eq!(fspindle.status, NodeStatus::Failed);
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_exec(path: &std::path::Path, body: &str) {
    std::fs::write(path, body).expect("write script");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

#[tokio::test]
async fn partial_subcommand_warnings_preserved_and_query_client_uses_cred_file() {
    let dir = std::env::temp_dir().join(format!("fabric-audit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let _guard = TempDirGuard(dir.clone());

    let stub = dir.join("fabric-stub.sh");
    write_exec(
        &stub,
        r#"#!/bin/sh
case "$1" in
  snapshot) echo '{"schema_version":"fabric.cli.v1","command":"snapshot","data":{"timestamp_unix_ms":100,"hostname":"stub-host","memory":{"mem_total_bytes":1000,"mem_available_bytes":600}}}' ;;
  blame) echo "blame subsystem unavailable" >&2; exit 2 ;;
  drift) echo '{"schema_version":"fabric.cli.v99","command":"drift","data":{}}' ;;
  query) echo "parquet scan failed" >&2; exit 3 ;;
  lineage) echo '{"schema_version":"fabric.cli.v1","command":"lineage","data":{"target":"app.slice","matched_roots":["slice:app.slice"],"direction":"downstream","max_depth":2,"nodes":[],"edges":[]}}' ;;
  *) echo "stub error" >&2; exit 1 ;;
esac
"#,
    );

    let client = FabricClient::with_bin(Some(stub), None);
    let bundle = client.collect().await;
    assert!(bundle.online, "snapshot succeeded so bundle must be online");
    assert!(bundle.error.is_none());
    assert!(
        bundle
            .warnings
            .iter()
            .any(|w| w.contains("blame: blame subsystem unavailable"))
    );
    assert!(
        bundle
            .warnings
            .iter()
            .any(|w| w.contains("drift:") && w.contains("schema_version"))
    );

    let hist_err = client.try_query_mem_history().await.unwrap_err();
    assert!(hist_err.contains("parquet scan failed"));
    assert!(client.collect_blame("invalid_res").await.is_err());
    let lin = client
        .collect_lineage("app.slice")
        .await
        .expect("lineage stub ok");
    assert_eq!(lin.target, "app.slice");

    let cred = dir.join("cred.token");
    std::fs::write(&cred, "tok-never-echoed-secret\n").expect("write cred");
    let qstub = dir.join("fabric-query-stub.sh");
    write_exec(
        &qstub,
        r#"#!/bin/sh
if [ -n "${FABRIC_CREDENTIAL:-}" ]; then
  echo "FABRIC_CREDENTIAL must not be set in child env" >&2
  exit 1
fi
TOK="$(tr -d '\r\n' < "$FABRIC_CREDENTIAL_FILE")"
if [ "$1" = "progress" ] && [ "$FABRIC_ENDPOINT" = "127.0.0.1:17440" ] && [ "$TOK" = "tok-never-echoed-secret" ]; then
  echo '{"Progress":{"canonical_through":42}}'
else
  echo "bad token $TOK" >&2
  exit 1
fi
"#,
    );
    let qclient = FabricQueryClient::with_bin(Some(qstub.clone()), "127.0.0.1:17440", &cred);
    let progress = qclient.progress().await.expect("progress ok");
    assert_eq!(progress["Progress"]["canonical_through"], 42);

    let bad_q = FabricQueryClient::with_bin(Some(qstub), "wrong:1", &cred);
    let qerr = bad_q.progress().await.unwrap_err();
    assert!(
        !qerr.contains("tok-never-echoed-secret"),
        "token leaked in error: {qerr}"
    );
    assert!(qerr.contains("[REDACTED]"));
}
