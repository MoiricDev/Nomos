//! Resource scope guard and 5-entry hard deny-list.
//!
//! Guarantees cluster infrastructure and legacy `offload-port` resources are
//! never auto-mutated.

/// Label key required on all `nomos-offload` managed resources.
pub const MANAGED_LABEL_KEY: &str = "managed_by";
/// Label value required on all `nomos-offload` managed resources.
pub const MANAGED_LABEL_VAL: &str = "nomos-offload";
/// Legacy label key used by `offload-port` (classified as [`ResourceClass::LegacyAuditOnly`]).
pub const LEGACY_MANAGED_LABEL_KEY: &str = "managed-by";
/// Legacy label value used by `offload-port`.
pub const LEGACY_MANAGED_LABEL_VAL: &str = "offload-port";

/// Hard deny-list of protected cluster VMs and disks.
pub const HARD_DENY_LIST: [&str; 5] = [
    "nomos-hub",
    "nomos-telemetry-01",
    "nomos-db",
    "disk-nomos-telemetry-01-vol",
    "disk-nomos-db-vol",
];

/// Classification of a cloud resource for mutation authorization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceClass {
    /// Protected by [`HARD_DENY_LIST`]; mutation is strictly forbidden.
    DenyListed,
    /// Dual-checked `nomos-offload` resource; eligible for lifecycle management.
    ScopedManaged,
    /// Legacy `offload-port` or `managed-by` resource; audit only, never auto-mutated.
    LegacyAuditOnly,
    /// Unlabeled or mismatched resource; audit warning only.
    UnlabeledAuditWarn,
}

/// Validates `<job>` in `offload-<job>`: `1..=48` ASCII `[a-z0-9-]` with no
/// leading or trailing hyphen.
pub fn is_valid_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-')
}

/// Validates `offload-<job>` resource names.
pub fn is_valid_offload_name(name: &str) -> bool {
    let Some(suffix) = name.strip_prefix("offload-") else {
        return false;
    };
    is_valid_job_id(suffix)
}

/// Classifies a resource using the built-in 5-entry deny-list, dual scope check,
/// and legacy `offload-port` audit-only guard.
///
/// Complexity: $O(1)$ time, $O(1)$ auxiliary space.
pub fn classify_resource(
    name: &str,
    managed_by_label: Option<&str>,
    legacy_managed_by_label: Option<&str>,
) -> ResourceClass {
    classify_resource_with_deny_list(name, managed_by_label, legacy_managed_by_label, &[])
}

/// Classifies a resource using [`HARD_DENY_LIST`], an operator-supplied
/// `extra_deny_list`, the dual `nomos-offload` scope check, and legacy
/// `offload-port` audit-only guard.
///
/// Complexity: $O(\lvert D \rvert)$ time where $\lvert D \rvert$ is the number
/// of deny-list entries scanned, $O(1)$ auxiliary space.
pub fn classify_resource_with_deny_list(
    name: &str,
    managed_by_label: Option<&str>,
    legacy_managed_by_label: Option<&str>,
    extra_deny_list: &[&str],
) -> ResourceClass {
    if HARD_DENY_LIST.contains(&name) || extra_deny_list.contains(&name) {
        return ResourceClass::DenyListed;
    }
    if managed_by_label == Some(MANAGED_LABEL_VAL) && is_valid_offload_name(name) {
        return ResourceClass::ScopedManaged;
    }
    if managed_by_label == Some(LEGACY_MANAGED_LABEL_VAL)
        || legacy_managed_by_label == Some(LEGACY_MANAGED_LABEL_VAL)
        || legacy_managed_by_label.is_some()
    {
        return ResourceClass::LegacyAuditOnly;
    }
    ResourceClass::UnlabeledAuditWarn
}
