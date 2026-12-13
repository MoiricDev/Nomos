//! Kani 0.68.0 bounded verification harnesses.

#[cfg(kani)]
mod kani_harnesses {
    use crate::core::{
        FixedAuthority, FixedFence, ViolationKind, validate_commit_fence,
        validate_proposal_authority,
    };
    use crate::frames::{DiffClass, QueryOutcome, classify_diff_outcomes};

    #[kani::proof]
    fn proposal_preserves_authority() {
        let pre = FixedAuthority {
            spec_root: kani::any(),
            keys_digest: kani::any(),
            lowering_registry_digest: kani::any(),
            gate_policy_digest: kani::any(),
        };
        let expected_spec: [u8; 32] = kani::any();
        let post = FixedAuthority {
            spec_root: kani::any(),
            keys_digest: kani::any(),
            lowering_registry_digest: kani::any(),
            gate_policy_digest: kani::any(),
        };
        match validate_proposal_authority(pre, expected_spec, post) {
            Ok(out) => {
                assert!(expected_spec == pre.spec_root);
                assert!(out.spec_root == pre.spec_root);
                assert!(out.keys_digest == pre.keys_digest);
                assert!(out.lowering_registry_digest == pre.lowering_registry_digest);
                assert!(out.gate_policy_digest == pre.gate_policy_digest);
            }
            Err(ViolationKind::StaleFence) => {
                assert!(expected_spec != pre.spec_root);
            }
            Err(ViolationKind::AuthorityViolation) => {
                assert!(expected_spec == pre.spec_root && post != pre);
            }
            Err(_) => unreachable!(),
        }
    }

    #[kani::proof]
    fn diff_classifies() {
        let old_mask: u8 = kani::any();
        let new_mask: u8 = kani::any();
        kani::assume(old_mask < 16 && new_mask < 16);

        let q_plus = if (new_mask & !old_mask) != 0 {
            QueryOutcome::ReplayedSat
        } else {
            QueryOutcome::CheckedUnsat
        };
        let q_minus = if (old_mask & !new_mask) != 0 {
            QueryOutcome::ReplayedSat
        } else {
            QueryOutcome::CheckedUnsat
        };
        let cls = classify_diff_outcomes(q_plus, q_minus);
        let new_sub_old = (new_mask & !old_mask) == 0;
        let old_sub_new = (old_mask & !new_mask) == 0;
        match cls {
            DiffClass::Equivalent => {
                assert!(old_mask == new_mask);
            }
            DiffClass::StrictRefinement => {
                assert!(new_sub_old && old_mask != new_mask);
            }
            DiffClass::StrictRelaxation => {
                assert!(old_sub_new && old_mask != new_mask);
            }
            DiffClass::Incomparable => {
                assert!(!new_sub_old && !old_sub_new);
            }
            DiffClass::Partial { .. } => unreachable!(),
        }
    }

    #[kani::proof]
    fn frame_version_commit_fencing() {
        let fence = FixedFence {
            expected_schema: kani::any(),
            expected_encoding: kani::any(),
            expected_epoch: kani::any(),
            expected_spec_root: kani::any(),
            expected_parent_head: kani::any(),
            actual_schema: kani::any(),
            actual_encoding: kani::any(),
            actual_epoch: kani::any(),
            actual_spec_root: kani::any(),
            actual_parent_head: kani::any(),
        };
        let a: u64 = kani::any();
        let b: u64 = kani::any();
        let cap: u64 = kani::any();
        match validate_commit_fence(fence, a, b, cap) {
            Ok(total) => {
                assert!(fence.expected_schema == fence.actual_schema);
                assert!(fence.expected_encoding == fence.actual_encoding);
                assert!(fence.expected_epoch == fence.actual_epoch);
                assert!(fence.expected_spec_root == fence.actual_spec_root);
                assert!(fence.expected_parent_head == fence.actual_parent_head);
                assert!(total == a + b && total <= cap);
            }
            Err(ViolationKind::StaleFence) => {
                assert!(
                    fence.expected_schema != fence.actual_schema
                        || fence.expected_encoding != fence.actual_encoding
                        || fence.expected_epoch != fence.actual_epoch
                        || fence.expected_spec_root != fence.actual_spec_root
                        || fence.expected_parent_head != fence.actual_parent_head
                );
            }
            Err(ViolationKind::DoubleSpendMerge) => {
                assert!(a.checked_add(b).is_none_or(|t| t > cap));
            }
            Err(_) => unreachable!(),
        }
    }
}
