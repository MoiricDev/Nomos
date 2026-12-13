use fabric_telemetry::{
    FabricClient, FabricCustody, FabricEnvelope, FabricSnapshot, custody_lag, fabric_to_diagram,
    mock_fabric_bundle,
};
use iso_diagram::layout::compile_layout;

#[test]
fn parses_fabric_cli_v1_snapshot_and_custody_envelopes() {
    let snap_json = r#"{
        "schema_version": "fabric.cli.v1",
        "generated_at_unix_ms": 1795113125304,
        "command": "snapshot",
        "data": {
            "timestamp_unix_ms": 1795113123300,
            "hostname": "fedora-blade",
            "psi": { "cpu_some": { "avg10": 9.08, "avg60": 12.2, "avg300": 12.97, "total_usec": 100 } },
            "memory": {
                "mem_total_bytes": 33489129472,
                "mem_available_bytes": 26103709696,
                "swap_total_bytes": 8589930496,
                "swap_used_bytes": 3795132416,
                "zram": { "device": "zram0", "compression_ratio": 3.095, "compr_data_size_bytes": 1135854598 }
            },
            "mounts": [],
            "slices": [],
            "agents": [],
            "self_health": { "pid": 16498, "rss_bytes": 56565760, "open_fds": 17, "fabrico11y_slice_confined": true }
        }
    }"#;
    let parsed_snap: FabricEnvelope<FabricSnapshot> =
        serde_json::from_str(snap_json).expect("valid snapshot envelope");
    assert_eq!(parsed_snap.data.hostname, "fedora-blade");
    assert!((parsed_snap.data.psi.cpu_some.avg10 - 9.08).abs() < 1e-4);

    let custody_json = r#"{
        "schema_version": "fabric.cli.v1",
        "generated_at_unix_ms": 1795113125455,
        "command": "custody",
        "data": {
            "spindle_socket": "/run/user/1000/spindle/spindle.sock",
            "spindle_online": true,
            "spindle_origin": "spindle-24aa",
            "records": 130,
            "highest_record_id": 130,
            "canonical_through": 130,
            "server_endpoint": "127.0.0.1:17440",
            "server_online": true,
            "server_frontiers": { "spindle-24aa": 130 }
        }
    }"#;
    let parsed_cust: FabricEnvelope<FabricCustody> =
        serde_json::from_str(custody_json).expect("valid custody envelope");
    assert_eq!(custody_lag(&parsed_cust.data), 0);
    assert_eq!(parsed_cust.data.records, 130);
}

#[test]
fn mock_fabric_bundle_compiles_cleanly_into_orthogonal_25d_diagram() {
    let bundle = mock_fabric_bundle();
    assert!(bundle.online);
    assert_eq!(bundle.metric_series.len(), 16);

    let diag = fabric_to_diagram(&bundle);
    assert_eq!(diag.zones.len(), 3);
    assert!(diag.nodes.len() >= 10);

    let layout = compile_layout(&diag);
    for edge in &layout.edges {
        for w in edge.points.windows(2) {
            let du = (w[1].0 - w[0].0).abs();
            let dv = (w[1].1 - w[0].1).abs();
            assert!((du < 1e-4) ^ (dv < 1e-4), "non-orthogonal segment");
        }
    }
}

#[tokio::test]
async fn live_fabric_cli_collects_when_present_or_fails_gracefully() {
    let client = FabricClient::detect(None);
    let bundle = client.collect().await;
    if client.is_available() {
        assert!(bundle.snapshot.is_some() || bundle.error.is_some());
    } else {
        assert!(!bundle.online);
    }
}
