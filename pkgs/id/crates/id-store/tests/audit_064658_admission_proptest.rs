//! Property-based tests for `id_store::admission` (audit run 2026-12-25T06:46:58Z).
//!
//! Covers `OperationId` / `HookId` / `Annotation` ASCII label validation,
//! `AdmissionClaims::bridge` invariants, and `FilePolicyEpochSource` fail-closed
//! missing/corrupt detection, monotonic advancement, and regression rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::admission::{
    AdmissionClaims, Annotation, FilePolicyEpochSource, HookId, MAX_ANNOTATION_BYTES_PER_HOOK,
    MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL, OperationId, POLICY_EPOCH_UNREADABLE,
    PolicyEpochError, PolicyEpochSource,
};
use proptest::prelude::*;
use tempfile::TempDir;

#[test]
fn admission_budget_constants_are_consistent() {
    assert!(MAX_ANNOTATIONS_PER_HOOK > 0);
    assert!(MAX_ANNOTATION_BYTES_PER_HOOK > 0);
    assert!(MAX_ANNOTATIONS_TOTAL >= MAX_ANNOTATIONS_PER_HOOK);
    assert_eq!(POLICY_EPOCH_UNREADABLE, u64::MAX);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_operation_id_and_hook_id_validate_visible_ascii_labels(
        s in "[ -~]{0,280}",
    ) {
        let valid = !s.is_empty() && s.len() <= 255 && s.bytes().all(|b| b.is_ascii_graphic());
        let op_res = OperationId::new(s.clone());
        let hook_res = HookId::new(s.clone());

        prop_assert_eq!(op_res.is_ok(), valid);
        prop_assert_eq!(hook_res.is_ok(), valid);
        if let Ok(op) = op_res {
            prop_assert_eq!(op.as_str(), s.as_str());
        }
        if let Ok(hook) = hook_res {
            prop_assert_eq!(hook.as_str(), s.as_str());
        }
    }

    #[test]
    fn prop_annotation_preserves_valid_fields_and_rejects_empty_labels(
        ns in "[a-zA-Z0-9._-]{1,32}",
        key in "[a-zA-Z0-9._-]{1,32}",
        val in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let ann = Annotation::new(ns.clone(), key.clone(), val.clone()).expect("valid annotation");
        prop_assert_eq!(ann.namespace(), ns.as_str());
        prop_assert_eq!(ann.key(), key.as_str());
        prop_assert_eq!(ann.value(), val.as_slice());

        prop_assert!(Annotation::new("", key.clone(), val.clone()).is_err());
        prop_assert!(Annotation::new(ns, "", val).is_err());
    }

    #[test]
    fn prop_admission_claims_bridge_roundtrips_peer_binding_and_keys(
        peer in "[a-z0-9-]{1,24}",
        binding in "[a-z0-9-]{1,24}",
        topic in "[a-z0-9/._-]{1,24}",
        peer_key in proptest::option::of(any::<[u8; 32]>()),
        author_keys in proptest::collection::vec(any::<[u8; 32]>(), 0..=4),
    ) {
        let claims = AdmissionClaims::bridge(
            peer.clone(),
            binding.clone(),
            topic.clone(),
            peer_key,
            author_keys.clone(),
        )
        .expect("valid bridge claims");
        prop_assert_eq!(claims.peer_id(), peer.as_str());
        prop_assert_eq!(claims.binding_id(), binding.as_str());
        prop_assert_eq!(claims.topic(), topic.as_str());
        prop_assert_eq!(claims.peer_key(), peer_key.as_ref());
        // `AdmissionClaims::bridge` canonicalises its author keys:
        // "Author keys are sorted and deduplicated" (admission.rs),
        // so the stored keys are the sorted, deduplicated input, not
        // the input in its original order.
        let mut expected_keys = author_keys.clone();
        expected_keys.sort_unstable();
        expected_keys.dedup();
        prop_assert_eq!(claims.author_keys(), expected_keys.as_slice());
    }

    #[test]
    fn prop_file_policy_epoch_source_is_fail_closed_and_strictly_monotone(
        initial in 0u64..1_000_000u64,
        deltas in proptest::collection::vec(0u64..=50u64, 1..=10),
    ) {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("policy.epoch");
        let src = FilePolicyEpochSource::new(&path);
        prop_assert_eq!(src.path(), path.as_path());

        // Missing file must fail closed with PolicyEpochError::Missing.
        prop_assert_eq!(src.current_epoch(), Err(PolicyEpochError::Missing));

        let mut current = src.advance_to(initial).expect("initial advance");
        prop_assert_eq!(current, initial);
        prop_assert_eq!(src.current_epoch(), Ok(current));

        for delta in deltas {
            if delta == 0 {
                let err = src.advance_to(current);
                prop_assert_eq!(
                    err,
                    Err(PolicyEpochError::Regression {
                        current,
                        attempted: current,
                    })
                );
            } else {
                let next = current.saturating_add(delta);
                if next > current {
                    let advanced = src.advance_to(next).expect("strict advance succeeds");
                    prop_assert_eq!(advanced, next);
                    current = next;
                }
            }
            // Re-opening from a fresh FilePolicyEpochSource observes the durable epoch.
            let reopened = FilePolicyEpochSource::new(&path);
            prop_assert_eq!(reopened.current_epoch(), Ok(current));
        }
    }

    #[test]
    fn prop_file_policy_epoch_source_rejects_corrupt_records_without_overwriting(
        bad in "[a-zA-Z!@#$%^&* ]{1,32}",
        attempt in 1u64..1000u64,
    ) {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("corrupt.epoch");
        std::fs::write(&path, bad.as_bytes()).expect("write corrupt epoch");

        let src = FilePolicyEpochSource::new(&path);
        prop_assert!(matches!(src.current_epoch(), Err(PolicyEpochError::Corrupt { .. })), "expected Corrupt");
        prop_assert!(matches!(src.advance_to(attempt), Err(PolicyEpochError::Corrupt { .. })), "expected Corrupt on advance");

        // Corrupt bytes must remain untouched on disk.
        let still = std::fs::read(&path).expect("read corrupt file");
        prop_assert_eq!(still.as_slice(), bad.as_bytes());
    }
}
