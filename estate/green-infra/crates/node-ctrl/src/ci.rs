use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const DEFAULT_SPOT_MACHINE_TYPE: &str = "e2-standard-4";
pub const DEFAULT_SPOT_PROVISIONING_MODEL: &str = "SPOT";
pub const DEFAULT_BATCH_REGION: &str = "us-central1";
pub const DEFAULT_BATCH_IMAGE: &str = "docker.io/library/rust:1-slim";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushTrigger {
    pub repo: String,
    pub change_id: String,
    pub commit_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpotJobState {
    Queued,
    Superseded,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotJobRecord {
    pub job_id: String,
    pub repo: String,
    pub change_id: String,
    pub commit_id: String,
    pub machine_type: String,
    pub provisioning_model: String,
    pub state: SpotJobState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchOutcome {
    pub started_job: SpotJobRecord,
    pub cancelled_job_id: Option<String>,
}

/// Pure Sans-I/O configuration for rendering GCP Cloud Batch v1 Spot job specs (scale-to-0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotBatchJobConfig {
    pub project_id: String,
    pub region: String,
    pub network: String,
    pub subnetwork: String,
    pub container_image: String,
    pub commands: Vec<String>,
    pub max_run_duration_secs: u64,
    pub max_retry_count: u32,
}

impl SpotBatchJobConfig {
    pub fn default_for_project(project_id: &str) -> Self {
        let region = DEFAULT_BATCH_REGION.to_owned();
        Self {
            project_id: project_id.to_owned(),
            network: format!("projects/{project_id}/global/networks/green-infra-vpc"),
            subnetwork: format!(
                "projects/{project_id}/regions/{region}/subnetworks/green-infra-ipv6-only"
            ),
            region,
            container_image: DEFAULT_BATCH_IMAGE.to_owned(),
            commands: vec![
                "cargo".into(),
                "test".into(),
                "--workspace".into(),
                "--offline".into(),
            ],
            max_run_duration_secs: 1800,
            max_retry_count: 1,
        }
    }
}

/// Pure Sans-I/O Cloud Batch v1 HTTP request descriptors for job creation and superseding cancel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotBatchRequest {
    pub create_url: String,
    pub cancel_url: Option<String>,
    pub job_id: String,
    pub payload: Value,
}

/// Sanitizes an arbitrary identifier into a deterministic GCP label value (`[a-z0-9_-]`, <= 63).
pub fn sanitize_batch_label(raw: &str) -> String {
    let sanitized: String = raw
        .chars()
        .map(|c| {
            let lower = c.to_ascii_lowercase();
            if lower.is_ascii_alphanumeric() || lower == '-' || lower == '_' {
                lower
            } else {
                '-'
            }
        })
        .take(63)
        .collect();
    if sanitized.is_empty() {
        "unknown".into()
    } else {
        sanitized
    }
}

/// Pure Sans-I/O GCP Cloud Batch v1 Spot (`e2-standard-4`, scale-to-0) Job JSON specification builder.
pub fn build_spot_batch_job_json(record: &SpotJobRecord, cfg: &SpotBatchJobConfig) -> Value {
    let mut env_vars = BTreeMap::new();
    env_vars.insert("GREEN_INFRA_CHANGE_ID", record.change_id.as_str());
    env_vars.insert("GREEN_INFRA_COMMIT_ID", record.commit_id.as_str());
    env_vars.insert("GREEN_INFRA_JOB_ID", record.job_id.as_str());
    env_vars.insert("GREEN_INFRA_REPO", record.repo.as_str());
    env_vars.insert("GREEN_INFRA_SCALE_TO_ZERO", "true");

    let mut labels = BTreeMap::new();
    labels.insert("change-id", sanitize_batch_label(&record.change_id));
    labels.insert("commit-id", sanitize_batch_label(&record.commit_id));
    labels.insert("managed-by", "green-infra".to_owned());
    labels.insert("provisioning", "spot".to_owned());
    labels.insert("repo", sanitize_batch_label(&record.repo));
    labels.insert("scale-to-zero", "true".to_owned());

    json!({
        "taskGroups": [{
            "taskCount": 1,
            "parallelism": 1,
            "taskSpec": {
                "runnables": [{
                    "container": {
                        "imageUri": cfg.container_image,
                        "commands": cfg.commands,
                    }
                }],
                "computeResource": { "cpuMilli": 4000, "memoryMib": 16384 },
                "maxRetryCount": cfg.max_retry_count,
                "maxRunDuration": format!("{}s", cfg.max_run_duration_secs),
                "environment": { "variables": env_vars }
            }
        }],
        "allocationPolicy": {
            "location": { "allowedLocations": [format!("regions/{}", cfg.region)] },
            "instances": [{
                "policy": {
                    "machineType": record.machine_type,
                    "provisioningModel": record.provisioning_model
                }
            }],
            "network": {
                "networkInterfaces": [{
                    "network": cfg.network,
                    "subnetwork": cfg.subnetwork,
                    "noExternalIpAddress": true
                }]
            }
        },
        "logsPolicy": { "destination": "CLOUD_LOGGING" },
        "labels": labels
    })
}

/// Builds deterministic Cloud Batch create + optional superseding cancel request descriptors.
pub fn build_spot_batch_request(
    outcome: &DispatchOutcome,
    cfg: &SpotBatchJobConfig,
) -> SpotBatchRequest {
    let base = format!(
        "https://batch.googleapis.com/v1/projects/{}/locations/{}/jobs",
        cfg.project_id, cfg.region
    );
    let job_id = outcome.started_job.job_id.clone();
    let create_url = format!("{base}?job_id={job_id}");
    let cancel_url = outcome
        .cancelled_job_id
        .as_ref()
        .map(|old_id| format!("{base}/{old_id}"));
    let payload = build_spot_batch_job_json(&outcome.started_job, cfg);
    SpotBatchRequest {
        create_url,
        cancel_url,
        job_id,
        payload,
    }
}

/// Pure Sans-I/O Cloud Batch Spot dispatcher enforcing superseding cancellation per `ChangeId`.
#[derive(Debug, Default)]
pub struct SpotCiDispatcher {
    next_id: u64,
    active_by_change: BTreeMap<(String, String), String>,
    jobs: BTreeMap<String, SpotJobRecord>,
}

impl SpotCiDispatcher {
    pub fn on_push(&mut self, trigger: PushTrigger) -> DispatchOutcome {
        let key = (trigger.repo.clone(), trigger.change_id.clone());
        let cancelled_job_id = self.active_by_change.remove(&key).inspect(|old_id| {
            if let Some(old_job) = self.jobs.get_mut(old_id) {
                old_job.state = SpotJobState::Superseded;
            }
        });

        self.next_id = self.next_id.saturating_add(1);
        let job_id = format!("batch-spot-{:06}", self.next_id);
        let record = SpotJobRecord {
            job_id: job_id.clone(),
            repo: trigger.repo,
            change_id: trigger.change_id,
            commit_id: trigger.commit_id,
            machine_type: DEFAULT_SPOT_MACHINE_TYPE.into(),
            provisioning_model: DEFAULT_SPOT_PROVISIONING_MODEL.into(),
            state: SpotJobState::Queued,
        };
        self.active_by_change.insert(key, job_id.clone());
        self.jobs.insert(job_id, record.clone());
        DispatchOutcome {
            started_job: record,
            cancelled_job_id,
        }
    }

    /// Marks an active job completed and returns scale-to-0 active capacity.
    pub fn complete(&mut self, job_id: &str) -> bool {
        let Some(job) = self.jobs.get_mut(job_id) else {
            return false;
        };
        if job.state != SpotJobState::Queued {
            return false;
        }
        job.state = SpotJobState::Completed;
        let key = (job.repo.clone(), job.change_id.clone());
        if self.active_by_change.get(&key).map(String::as_str) == Some(job_id) {
            self.active_by_change.remove(&key);
        }
        true
    }

    pub fn job(&self, job_id: &str) -> Option<&SpotJobRecord> {
        self.jobs.get(job_id)
    }

    pub fn active_count(&self) -> usize {
        self.active_by_change.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_job_json_is_deterministic_spot_e2_standard_4_scale_to_zero() {
        let mut dispatcher = SpotCiDispatcher::default();
        let outcome = dispatcher.on_push(PushTrigger {
            repo: "green-infra".into(),
            change_id: "vvttovwt".into(),
            commit_id: "bb83dbb6".into(),
        });
        let cfg = SpotBatchJobConfig::default_for_project("moiric");

        let spec_a = build_spot_batch_job_json(&outcome.started_job, &cfg);
        let spec_b = build_spot_batch_job_json(&outcome.started_job, &cfg);
        assert_eq!(spec_a, spec_b);
        assert_eq!(
            serde_json::to_string(&spec_a).unwrap(),
            serde_json::to_string(&spec_b).unwrap()
        );

        let policy = &spec_a["allocationPolicy"]["instances"][0]["policy"];
        assert_eq!(policy["machineType"], "e2-standard-4");
        assert_eq!(policy["provisioningModel"], "SPOT");
        assert_eq!(
            spec_a["allocationPolicy"]["network"]["networkInterfaces"][0]["noExternalIpAddress"],
            true
        );
        assert_eq!(spec_a["taskGroups"][0]["taskCount"], 1);
        assert_eq!(spec_a["taskGroups"][0]["parallelism"], 1);
        assert_eq!(
            spec_a["taskGroups"][0]["taskSpec"]["computeResource"]["cpuMilli"],
            4000
        );
        assert_eq!(
            spec_a["taskGroups"][0]["taskSpec"]["computeResource"]["memoryMib"],
            16384
        );
        assert_eq!(spec_a["labels"]["scale-to-zero"], "true");
        assert_eq!(spec_a["labels"]["change-id"], "vvttovwt");
        assert_eq!(
            spec_a["taskGroups"][0]["taskSpec"]["environment"]["variables"]["GREEN_INFRA_SCALE_TO_ZERO"],
            "true"
        );
    }

    #[test]
    fn superseding_change_id_emits_cancel_url_and_scales_back_to_zero_on_complete() {
        let mut dispatcher = SpotCiDispatcher::default();
        let cfg = SpotBatchJobConfig::default_for_project("moiric");

        let first = dispatcher.on_push(PushTrigger {
            repo: "green-infra".into(),
            change_id: "kxzr1234".into(),
            commit_id: "commit-1".into(),
        });
        let req1 = build_spot_batch_request(&first, &cfg);
        assert_eq!(req1.cancel_url, None);
        assert_eq!(
            req1.create_url,
            "https://batch.googleapis.com/v1/projects/moiric/locations/us-central1/jobs?job_id=batch-spot-000001"
        );

        let second = dispatcher.on_push(PushTrigger {
            repo: "green-infra".into(),
            change_id: "kxzr1234".into(),
            commit_id: "commit-2".into(),
        });
        let req2 = build_spot_batch_request(&second, &cfg);
        assert_eq!(
            req2.cancel_url.as_deref(),
            Some(
                "https://batch.googleapis.com/v1/projects/moiric/locations/us-central1/jobs/batch-spot-000001"
            )
        );
        assert_eq!(
            dispatcher.job("batch-spot-000001").unwrap().state,
            SpotJobState::Superseded
        );
        assert_eq!(dispatcher.active_count(), 1);

        assert!(dispatcher.complete("batch-spot-000002"));
        assert_eq!(dispatcher.active_count(), 0);
        assert!(!dispatcher.complete("batch-spot-000002"));
    }

    #[test]
    fn sanitize_batch_label_normalizes_and_truncates() {
        assert_eq!(sanitize_batch_label("Green/Infra@2026"), "green-infra-2026");
        assert_eq!(sanitize_batch_label(""), "unknown");
        assert_eq!(sanitize_batch_label(&"A".repeat(80)).len(), 63);
    }
}
