//! Property-based tests for federation slice `b01_key_lifecycle`.

use id_sync::federation::slices::b01_key_lifecycle::{
    KeyGeneration, KeyLineage, LifecycleError,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn key_generation_covers_half_open_validity_window(
        verifying_key in any::<[u8; 32]>(),
        valid_from in any::<u64>(),
        valid_until in prop::option::of(any::<u64>()),
        at in any::<u64>(),
    ) {
        let generation = KeyGeneration {
            generation: 1,
            verifying_key,
            valid_from,
            valid_until,
            supersedes: None,
            superseded_by: None,
        };
        let expected_covers = at >= valid_from && valid_until.is_none_or(|until| at < until);
        prop_assert_eq!(generation.covers(at), expected_covers);
        prop_assert_eq!(generation.is_current(), valid_until.is_none());
        prop_assert_eq!(generation.is_expired_at(at), valid_until.is_some_and(|until| at >= until));
        prop_assert_eq!(
            generation.remaining_validity_at(at),
            valid_until.map(|until| until.saturating_sub(at))
        );
        prop_assert_eq!(generation.fingerprint(), generation.fingerprint());
    }

    #[test]
    fn key_lineage_enroll_sets_generation_one_and_rejects_second_enroll(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        at in any::<u64>(),
    ) {
        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert!(lineage.current().is_none());

        prop_assert_eq!(lineage.enroll(key_a, at), Ok(1));
        prop_assert!(!lineage.is_empty());
        prop_assert_eq!(lineage.len(), 1);
        prop_assert_eq!(lineage.enroll(key_b, at), Err(LifecycleError::AlreadyEnrolled));
        prop_assert_eq!(lineage.active_generations_at(at), vec![1]);
    }
}
