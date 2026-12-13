//! Strict resource scoping, GCP identifier validation, and hard deny-list.
//! Guarantees unrelated or unlabeled cluster resources are NEVER auto-deleted.

pub const MANAGED_LABEL_KEY: &str = "managed_by";
pub const MANAGED_LABEL_VAL: &str = "offload-port";

pub const HARD_DENY_LIST: &[&str] = &[
    "node-ctrl",
    "node-vcs",
    "node-observability",
    "disk-node-observability-30g",
    "disk-node-vcs-20g",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceClass {
    DenyListed,
    ScopedManaged,
    UnlabeledAuditWarn,
}

/// Exact match for `^offload-[a-z0-9-]+$` (non-empty, no leading/trailing hyphen in suffix).
pub fn is_valid_offload_name(name: &str) -> bool {
    let Some(suffix) = name.strip_prefix("offload-") else {
        return false;
    };
    is_valid_job_id(suffix)
}

pub fn classify_resource(name: &str, managed_by_label: Option<&str>) -> ResourceClass {
    if HARD_DENY_LIST.contains(&name) {
        return ResourceClass::DenyListed;
    }
    if managed_by_label == Some(MANAGED_LABEL_VAL) && is_valid_offload_name(name) {
        return ResourceClass::ScopedManaged;
    }
    ResourceClass::UnlabeledAuditWarn
}

pub fn is_valid_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-')
}

/// Strict GCP project ID validation (`^[a-z][a-z0-9-]{4,28}[a-z0-9]$`).
pub fn is_valid_project_id(id: &str) -> bool {
    let b = id.as_bytes();
    (6..=30).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && (b[b.len() - 1].is_ascii_lowercase() || b[b.len() - 1].is_ascii_digit())
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// Strict GCP zone validation (`^[a-z]+-[a-z0-9]+-[a-z]$`, e.g. `us-central1-a`).
pub fn is_valid_zone(zone: &str) -> bool {
    let mut parts = zone.split('-');
    let (Some(a), Some(b), Some(c), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    !a.is_empty()
        && a.bytes().all(|x| x.is_ascii_lowercase())
        && !b.is_empty()
        && b.bytes()
            .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit())
        && c.len() == 1
        && c.as_bytes()[0].is_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_deny_listed_and_validates_identifiers() {
        assert_eq!(classify_resource("node-ctrl", Some(MANAGED_LABEL_VAL)), ResourceClass::DenyListed);
        assert_eq!(classify_resource("offload-cuda-42", Some(MANAGED_LABEL_VAL)), ResourceClass::ScopedManaged);
        assert_eq!(classify_resource("offload-cuda-42", None), ResourceClass::UnlabeledAuditWarn);
        assert!(is_valid_project_id("moiric"));
        assert!(!is_valid_project_id("--bad-flag"));
        assert!(!is_valid_project_id("a;rm -rf /"));
        assert!(is_valid_zone("us-central1-a"));
        assert!(!is_valid_zone("us-central1"));
        assert!(!is_valid_zone("us-central1-a;id"));
    }
}
