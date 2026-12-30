//! Black-box tests for `nomos-ctl observability {ingest-spindle,verify-live}` helpers.

use nomos_ctl::observability_live::{
    MAX_FABRIC_COLLECTION_LEN, chunk_payload_into_fabric_fields, deterministic_run_uuid,
    execute_observability_ingest_spindle, execute_observability_verify_live,
    extract_required_record_id, format_canonical_evidence_uri, format_spindle_source_uri,
    normalize_cloud_endpoint, validate_spindle_socket_path, verify_adapter_record_reply,
};
use serde_json::{Value, json};

fn assert_bounded(val: &Value) {
    match val {
        Value::Array(items) => {
            assert!(items.len() <= MAX_FABRIC_COLLECTION_LEN);
            for item in items {
                assert_bounded(item);
            }
        }
        Value::Object(map) => {
            assert!(map.len() <= MAX_FABRIC_COLLECTION_LEN);
            for v in map.values() {
                assert_bounded(v);
            }
        }
        _ => {}
    }
}

#[test]
fn socket_and_endpoint_guards_reject_volatile_and_local_17440() {
    assert!(validate_spindle_socket_path("").is_err());
    assert!(validate_spindle_socket_path("relative/spindle.sock").is_err());
    assert!(validate_spindle_socket_path("/tmp/spindle.sock").is_err());
    assert!(validate_spindle_socket_path("/var/tmp/spindle.sock").is_err());
    assert!(validate_spindle_socket_path("/dev/shm/spindle.sock").is_err());
    assert!(validate_spindle_socket_path("/run/shm/spindle.sock").is_err());
    assert!(validate_spindle_socket_path("/run/user/../tmp/spindle.sock").is_err());
    assert!(validate_spindle_socket_path("/run/user/1000/spindle/research-cloud.sock").is_ok());

    assert!(normalize_cloud_endpoint("").is_err());
    assert!(normalize_cloud_endpoint("127.0.0.1:17440").is_err());
    assert!(normalize_cloud_endpoint("http://127.0.0.1:17440").is_err());
    assert_eq!(
        normalize_cloud_endpoint("http://127.0.0.1:17441").expect("valid cloud endpoint"),
        "127.0.0.1:17441"
    );
}

#[test]
fn chunker_splits_oversized_arrays_and_scrubs_secrets() {
    let vals: Vec<f64> = (0..205).map(|i| 4.0 + (i as f64) * 0.001).collect();
    let tok = format!("{}{}", "sk-", "proj-1234567890abcdefghijklmnop");
    let raw = json!({
        "arm_name": "A5_five_plane_revdeq",
        "api_credential": tok,
        "diagnostics": {
            "val_nll": 5.1,
            "note": tok,
            "block_nlls": vals,
        }
    });
    let recs = chunk_payload_into_fabric_fields("test.kind", "sample.json", &raw);
    assert_eq!(recs.len(), 5);
    for rec in &recs {
        let obj = Value::Object(rec.clone());
        assert_bounded(&obj);
        let serialized = serde_json::to_string(&obj).expect("serialize");
        assert!(!serialized.contains("1234567890abcdefghijklmnop"));
    }
    assert_eq!(
        recs[0].get("event_kind").and_then(Value::as_str),
        Some("test.kind")
    );
    assert_eq!(
        recs[1].get("event_kind").and_then(Value::as_str),
        Some("test.kind.array_chunk")
    );
    assert_eq!(recs[1].get("chunk_index").and_then(Value::as_u64), Some(0));
    assert_eq!(recs[4].get("chunk_index").and_then(Value::as_u64), Some(3));
    assert_eq!(recs[4].get("total_chunks").and_then(Value::as_u64), Some(4));
}

#[test]
fn adapter_reply_uuid_and_record_id_extractors_fail_closed() {
    let u1 = deterministic_run_uuid("seed-alpha");
    let u2 = deterministic_run_uuid("seed-alpha");
    let u3 = deterministic_run_uuid("seed-beta");
    assert_eq!(u1, u2);
    assert_ne!(u1, u3);
    assert_eq!(u1.len(), 36);
    assert_eq!(&u1[14..15], "4");

    assert!(verify_adapter_record_reply(r#"{"admission":"invalid"}"#).is_err());
    assert!(verify_adapter_record_reply(r#"{"error":"broken"}"#).is_err());
    assert_eq!(
        verify_adapter_record_reply(r#"{"admission":{"accepted":{"sequence":77}}}"#).expect("ok"),
        77
    );
    assert_eq!(
        verify_adapter_record_reply(r#"{"admission":{"duplicate":{"sequence":12}}}"#).expect("dup"),
        12
    );

    assert!(extract_required_record_id(r#"{"highest_sequence_id":0}"#).is_err());
    assert_eq!(
        extract_required_record_id(r#"{"highest_sequence_id":818}"#).expect("seq"),
        818
    );
    assert_eq!(
        extract_required_record_id(r#"{"receipt":{"id":823}}"#).expect("receipt.id"),
        823
    );
    assert_eq!(
        extract_required_record_id(r#"{"flushed":{"record_id":787}}"#).expect("flushed"),
        787
    );
    assert_eq!(
        extract_required_record_id(r#"{"forwarded":{"record_id":729}}"#).expect("forwarded"),
        729
    );
}

#[test]
fn cli_handlers_reject_forbidden_socket_producer_and_local_17440() {
    let (_, code) = execute_observability_ingest_spindle(&json!({
        "spindle_socket": "/tmp/bad.sock",
        "payload": {"k": 1}
    }))
    .expect("structured reject");
    assert_eq!(code, 3);

    let (_, code) = execute_observability_ingest_spindle(&json!({
        "spindle_socket": "/run/user/1000/spindle/research-cloud.sock",
        "producer": "host",
        "payload": {"k": 1}
    }))
    .expect("structured reject");
    assert_eq!(code, 3);

    let (_, code) = execute_observability_ingest_spindle(&json!({
        "spindle_socket": "/run/user/1000/spindle/research-cloud.sock",
        "outbox_dir": "/data/fabrico11y/outboxes/bad",
        "payload": {"k": 1}
    }))
    .expect("structured reject");
    assert_eq!(code, 3);

    let (_, code) = execute_observability_verify_live(&json!({
        "endpoint": "127.0.0.1:17440",
        "credential_file": "/nonexistent",
        "origin": "spindle-abc",
        "authority": "00000000-0000-4000-8000-000000000000",
        "required_record_id": 1
    }))
    .expect("structured reject");
    assert_eq!(code, 3);
}

#[test]
fn dual_custody_uris_separate_per_origin_source_from_global_canonical_id() {
    let origin = "spindle-d8af92882f7b0658c994d6f20a08f2bc";
    assert_eq!(
        format_spindle_source_uri(origin, 847),
        "fabrico11y://origin/spindle-d8af92882f7b0658c994d6f20a08f2bc/source/847"
    );
    assert_eq!(
        format_canonical_evidence_uri(1451),
        "fabrico11y://canonical/1451"
    );
    assert_ne!(
        format_spindle_source_uri(origin, 847),
        format_canonical_evidence_uri(847)
    );
}
