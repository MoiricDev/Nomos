//! Scoped GCP read-only drift auditor and explosion-proof Spot launch planner.

use std::collections::BTreeSet;
use std::process::Command;

use crate::fsm::Profile;
use crate::scope::{MANAGED_LABEL_KEY, MANAGED_LABEL_VAL, ResourceClass, classify_resource};

pub const DEFAULT_PROJECT: &str = "moiric";
pub const DEFAULT_ZONE: &str = "us-central1-a";
pub const DEFAULT_BUCKET: &str = "moiric-offload-cache";
pub const BUCKET_WARN_BYTES: u64 = 30 * 1024 * 1024 * 1024; // 30 GiB

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudFinding {
    pub severity: &'static str, // "DRIFT" | "AUDIT_WARN"
    pub resource_type: &'static str,
    pub name: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct AuditReport {
    pub project: String,
    pub active_leases: u64,
    pub stale_leases: usize,
    pub suspect_leases: usize,
    pub scoped_orphans: usize,
    pub audit_warns: usize,
    pub bucket_bytes: Option<u64>,
    pub findings: Vec<CloudFinding>,
}

#[derive(Debug, Default)]
pub struct LeaseAuditSummary {
    pub active_leases: u64,
    pub stale_leases: usize,
    pub suspect_leases: usize,
    pub healthy_cloud_names: BTreeSet<String>,
    pub findings: Vec<CloudFinding>,
}

fn run_gcloud(args: &[&str]) -> Result<String, String> {
    let out = Command::new("gcloud")
        .env(
            "CLOUDSDK_METRICS_REQUEST_ATTRIBUTION",
            "agent-skills/1.0 (skill:gcloud; plugin:google-cloud-developer)",
        )
        .args(args)
        .output()
        .map_err(|e| format!("failed spawning gcloud: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "gcloud {:?} failed: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Parses `name\tmanaged_by_label` lines from `gcloud --format=value(name,labels.managed_by)`
/// without stripping leading tabs.
pub fn parse_tsv_resources(raw: &str) -> Vec<(String, Option<String>)> {
    raw.lines()
        .filter_map(|line| {
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                return None;
            }
            let mut cols = line.split('\t');
            let name = cols.next()?.trim();
            if name.is_empty() {
                return None;
            }
            let label = cols
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "None")
                .map(ToOwned::to_owned);
            Some((name.to_string(), label))
        })
        .collect()
}

pub struct CloudInventory<'a> {
    pub instances: &'a [(String, Option<String>)],
    pub disks: &'a [(String, Option<String>)],
    pub snapshots: &'a [String],
    pub bucket_result: Result<u64, String>,
}

pub fn audit_resources(
    project: &str,
    leases: LeaseAuditSummary,
    inv: CloudInventory<'_>,
) -> AuditReport {
    let mut findings = leases.findings;
    let mut scoped_orphans = 0usize;
    let mut audit_warns = 0usize;

    for (rtype, list) in [("instance", inv.instances), ("disk", inv.disks)] {
        for (name, label) in list {
            match classify_resource(name, label.as_deref()) {
                ResourceClass::ScopedManaged => {
                    if !leases.healthy_cloud_names.contains(name) {
                        scoped_orphans += 1;
                        findings.push(CloudFinding {
                            severity: "DRIFT",
                            resource_type: rtype,
                            name: name.clone(),
                            detail: "scoped offload resource has no matching healthy cloud-state lease"
                                .into(),
                        });
                    }
                }
                ResourceClass::DenyListed => {
                    audit_warns += 1;
                    findings.push(CloudFinding {
                        severity: "AUDIT_WARN",
                        resource_type: rtype,
                        name: name.clone(),
                        detail: "deny-listed cluster resource present (never auto-reaped)".into(),
                    });
                }
                ResourceClass::UnlabeledAuditWarn => {
                    audit_warns += 1;
                    findings.push(CloudFinding {
                        severity: "AUDIT_WARN",
                        resource_type: rtype,
                        name: name.clone(),
                        detail: "unlabeled/foreign resource present (read-only warning)".into(),
                    });
                }
            }
        }
    }

    for snap in inv.snapshots {
        audit_warns += 1;
        findings.push(CloudFinding {
            severity: "AUDIT_WARN",
            resource_type: "snapshot",
            name: snap.clone(),
            detail: "snapshot present in project (review retention)".into(),
        });
    }

    let bucket_bytes = match inv.bucket_result {
        Ok(bytes) => {
            if bytes > BUCKET_WARN_BYTES {
                audit_warns += 1;
                findings.push(CloudFinding {
                    severity: "AUDIT_WARN",
                    resource_type: "bucket",
                    name: DEFAULT_BUCKET.into(),
                    detail: format!("bucket size {bytes} bytes exceeds 30 GiB threshold"),
                });
            }
            Some(bytes)
        }
        Err(err) => {
            audit_warns += 1;
            findings.push(CloudFinding {
                severity: "AUDIT_WARN",
                resource_type: "bucket",
                name: DEFAULT_BUCKET.into(),
                detail: format!("gcloud storage du failed: {err}"),
            });
            None
        }
    };

    AuditReport {
        project: project.to_string(),
        active_leases: leases.active_leases,
        stale_leases: leases.stale_leases,
        suspect_leases: leases.suspect_leases,
        scoped_orphans,
        audit_warns,
        bucket_bytes,
        findings,
    }
}

pub fn run_live_audit(project: &str, leases: LeaseAuditSummary) -> Result<AuditReport, String> {
    let proj_flag = format!("--project={project}");
    let inst_raw = run_gcloud(&["compute", "instances", "list", &proj_flag, "--format=value(name,labels.managed_by)", "--quiet"])?;
    let disk_raw = run_gcloud(&["compute", "disks", "list", &proj_flag, "--format=value(name,labels.managed_by)", "--quiet"])?;
    let snap_raw = run_gcloud(&["compute", "snapshots", "list", &proj_flag, "--format=value(name)", "--quiet"])?;
    let bucket_result = run_gcloud(&["storage", "du", "--summarize", &format!("gs://{DEFAULT_BUCKET}"), &proj_flag, "--quiet"]).and_then(|s| {
        s.split_ascii_whitespace()
            .next()
            .and_then(|n| n.parse::<u64>().ok())
            .ok_or_else(|| format!("unparseable du output: {s:?}"))
    });

    let instances = parse_tsv_resources(&inst_raw);
    let disks = parse_tsv_resources(&disk_raw);
    let snapshots: Vec<String> = snap_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    Ok(audit_resources(
        project,
        leases,
        CloudInventory {
            instances: &instances,
            disks: &disks,
            snapshots: &snapshots,
            bucket_result,
        },
    ))
}

/// Builds deterministic, explosion-proof `gcloud compute instances create` args.
pub fn build_launch_args(
    project: &str,
    zone: &str,
    job_id: &str,
    profile: Profile,
    max_run_mins: u64,
) -> Vec<String> {
    let instance_name = format!("offload-{job_id}");
    let deadman_secs = (max_run_mins + 5) * 60;
    vec![
        "gcloud".into(),
        "compute".into(),
        "instances".into(),
        "create".into(),
        instance_name,
        format!("--project={project}"),
        format!("--zone={zone}"),
        format!("--machine-type={}", profile.machine_type()),
        "--provisioning-model=SPOT".into(),
        format!("--max-run-duration={deadman_secs}s"),
        "--instance-termination-action=DELETE".into(),
        format!(
            "--labels={MANAGED_LABEL_KEY}={MANAGED_LABEL_VAL},offload_profile={}",
            profile.as_str()
        ),
        format!("--service-account=sa-offload-worker-1@{project}.iam.gserviceaccount.com"),
        // Secret Manager has no granular legacy OAuth scope; least privilege is enforced by IAM on the dedicated SA.
        "--scopes=https://www.googleapis.com/auth/cloud-platform".into(),
        "--metadata=block-project-ssh-keys=TRUE".into(),
        "--boot-disk-auto-delete".into(),
        "--boot-disk-type=pd-balanced".into(),
        "--boot-disk-size=60GB".into(),
        "--quiet".into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_orphan_even_while_another_healthy_job_runs() {
        let mut leases = LeaseAuditSummary { active_leases: 1, ..Default::default() };
        leases.healthy_cloud_names.insert("offload-good-1".to_string());
        let inst = vec![
            ("offload-good-1".into(), Some(MANAGED_LABEL_VAL.into())),
            ("offload-zombie-2".into(), Some(MANAGED_LABEL_VAL.into())),
            ("node-ctrl".into(), Some(MANAGED_LABEL_VAL.into())),
            ("random-vm".into(), None),
        ];
        let inv = CloudInventory { instances: &inst, disks: &[], snapshots: &[], bucket_result: Ok(1_000) };
        let rep = audit_resources("moiric", leases, inv);
        assert_eq!(rep.scoped_orphans, 1);
        assert_eq!(rep.audit_warns, 2);
        assert_eq!(rep.findings[0].name, "offload-zombie-2");
        assert_eq!(rep.findings[0].severity, "DRIFT");
    }

    #[test]
    fn tsv_parser_ignores_empty_name_with_leading_tab() {
        let parsed = parse_tsv_resources("\toffload-port\noffload-ok\toffload-port\n");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].0, "offload-ok");
    }

    #[test]
    fn launch_args_interpolate_project_and_harden_metadata() {
        let args = build_launch_args("custom-proj", "us-central1-a", "rust-42", Profile::BuildCuda, 60);
        assert!(args.iter().any(|a| a == "--service-account=sa-offload-worker-1@custom-proj.iam.gserviceaccount.com"));
        assert!(args.iter().any(|a| a == "--scopes=https://www.googleapis.com/auth/cloud-platform"));
        assert!(args.iter().any(|a| a == "--metadata=block-project-ssh-keys=TRUE"));
        assert!(args.iter().any(|a| a == "--max-run-duration=3900s"));
    }
}
