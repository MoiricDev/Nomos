use green_reconciler::engine::MonoTime;
use node_ctrl::ci::{
    PushTrigger, SpotBatchJobConfig, SpotCiDispatcher, SpotJobState, build_spot_batch_job_json,
    build_spot_batch_request,
};
use node_ctrl::lease::{LeaseError, LeaseStore};

#[tokio::test(flavor = "current_thread")]
async fn lease_store_enforces_expiry_revocation_and_token_budget() {
    let store = LeaseStore::open_in_memory().unwrap();
    let lease = store
        .mint("task-1", 500, 10_000, MonoTime(100), [0x11; 16])
        .await
        .unwrap();

    // Authorized debit within budget and TTL.
    let rec = store
        .authorize_and_debit(&lease.bearer_token, 300, MonoTime(500))
        .await
        .unwrap();
    assert_eq!(rec.used_tokens, 300);

    // Exceeding budget returns BudgetExceeded.
    assert!(matches!(
        store
            .authorize_and_debit(&lease.bearer_token, 250, MonoTime(600))
            .await,
        Err(LeaseError::BudgetExceeded { .. })
    ));

    // Past expiry returns Expired.
    assert!(matches!(
        store
            .authorize_and_debit(&lease.bearer_token, 50, MonoTime(10_200))
            .await,
        Err(LeaseError::Expired(_))
    ));

    // Revoking immediately rejects even before expiry.
    assert!(store.revoke(&lease.lease_id).await.unwrap());
    assert!(matches!(
        store
            .authorize_and_debit(&lease.bearer_token, 10, MonoTime(700))
            .await,
        Err(LeaseError::Revoked(_))
    ));
}

#[test]
fn spot_ci_dispatcher_supersedes_older_job_for_same_change_id() {
    let mut ci = SpotCiDispatcher::default();
    let r1 = ci.on_push(PushTrigger {
        repo: "green-infra".into(),
        change_id: "wypnszns".into(),
        commit_id: "commit-a".into(),
    });
    assert_eq!(r1.cancelled_job_id, None);
    assert_eq!(r1.started_job.machine_type, "e2-standard-4");
    assert_eq!(r1.started_job.provisioning_model, "SPOT");

    let r2 = ci.on_push(PushTrigger {
        repo: "green-infra".into(),
        change_id: "wypnszns".into(),
        commit_id: "commit-b".into(),
    });
    assert_eq!(
        r2.cancelled_job_id.as_deref(),
        Some(r1.started_job.job_id.as_str())
    );
    assert_eq!(
        ci.job(&r1.started_job.job_id).unwrap().state,
        SpotJobState::Superseded
    );
    assert_eq!(
        ci.job(&r2.started_job.job_id).unwrap().state,
        SpotJobState::Queued
    );
    assert_eq!(ci.active_count(), 1);
}

#[test]
fn spot_batch_job_json_and_cancel_isolation_across_change_ids() {
    let mut ci = SpotCiDispatcher::default();
    let cfg = SpotBatchJobConfig::default_for_project("moiric");

    let a1 = ci.on_push(PushTrigger {
        repo: "green-infra".into(),
        change_id: "chg-alpha".into(),
        commit_id: "c1".into(),
    });
    let b1 = ci.on_push(PushTrigger {
        repo: "green-infra".into(),
        change_id: "chg-beta".into(),
        commit_id: "c2".into(),
    });
    assert_eq!(ci.active_count(), 2);
    assert_eq!(build_spot_batch_request(&b1, &cfg).cancel_url, None);

    // Superseding chg-alpha cancels only a1, never b1.
    let a2 = ci.on_push(PushTrigger {
        repo: "green-infra".into(),
        change_id: "chg-alpha".into(),
        commit_id: "c3".into(),
    });
    let req_a2 = build_spot_batch_request(&a2, &cfg);
    assert_eq!(
        req_a2.cancel_url.as_deref(),
        Some(
            "https://batch.googleapis.com/v1/projects/moiric/locations/us-central1/jobs/batch-spot-000001"
        )
    );
    assert_eq!(
        ci.job(&a1.started_job.job_id).unwrap().state,
        SpotJobState::Superseded
    );
    assert_eq!(
        ci.job(&b1.started_job.job_id).unwrap().state,
        SpotJobState::Queued
    );
    assert_eq!(
        req_a2.payload,
        build_spot_batch_job_json(&a2.started_job, &cfg)
    );
    assert_eq!(
        req_a2.payload["allocationPolicy"]["instances"][0]["policy"]["machineType"],
        "e2-standard-4"
    );
    assert_eq!(
        req_a2.payload["allocationPolicy"]["instances"][0]["policy"]["provisioningModel"],
        "SPOT"
    );
}
