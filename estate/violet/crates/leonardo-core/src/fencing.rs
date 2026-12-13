//! Fixed-size authority and commit-fencing kernel shared with Kani harnesses.

use crate::core::ViolationKind;

/// Fixed-size authority snapshot shared with Kani bounded verification harnesses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixedAuthority {
    pub spec_root: [u8; 32],
    pub keys_digest: [u8; 32],
    pub lowering_registry_digest: [u8; 32],
    pub gate_policy_digest: [u8; 32],
}

/// Fixed-size commit fence parameters shared with Kani bounded verification harnesses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixedFence {
    pub expected_schema: u32,
    pub expected_encoding: u32,
    pub expected_epoch: u64,
    pub expected_spec_root: [u8; 32],
    pub expected_parent_head: [u8; 32],
    pub actual_schema: u32,
    pub actual_encoding: u32,
    pub actual_epoch: u64,
    pub actual_spec_root: [u8; 32],
    pub actual_parent_head: [u8; 32],
}

/// Fixed-size kernel check ensuring proposal transitions never modify authority fields.
pub fn validate_proposal_authority(
    pre_auth: FixedAuthority,
    expected_spec_root: [u8; 32],
    post_auth: FixedAuthority,
) -> Result<FixedAuthority, ViolationKind> {
    if expected_spec_root != pre_auth.spec_root {
        return Err(ViolationKind::StaleFence);
    }
    if post_auth != pre_auth {
        return Err(ViolationKind::AuthorityViolation);
    }
    Ok(post_auth)
}

/// Fixed-size kernel fence check including branch-merge budget double-spend protection.
pub fn validate_commit_fence(
    fence: FixedFence,
    branch_a_spend: u64,
    branch_b_spend: u64,
    budget_cap: u64,
) -> Result<u64, ViolationKind> {
    if fence.expected_schema != fence.actual_schema
        || fence.expected_encoding != fence.actual_encoding
        || fence.expected_epoch != fence.actual_epoch
        || fence.expected_spec_root != fence.actual_spec_root
        || fence.expected_parent_head != fence.actual_parent_head
    {
        return Err(ViolationKind::StaleFence);
    }
    let Some(total) = branch_a_spend.checked_add(branch_b_spend) else {
        return Err(ViolationKind::DoubleSpendMerge);
    };
    if total > budget_cap {
        return Err(ViolationKind::DoubleSpendMerge);
    }
    Ok(total)
}
