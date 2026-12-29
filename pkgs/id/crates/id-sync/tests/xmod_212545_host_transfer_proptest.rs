//! Additive cross-module property tests for `host` and `transfer`
//! (Run 20261224-212545, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::host::{Availability, EnvelopeReceived};
use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_availability_functor_and_predicate_laws(
        value in any::<i32>(),
        addend in -1000i32..=1000i32,
        factor in -10i32..=10i32,
    ) {
        let avail = Availability::Available(value);
        prop_assert!(avail.is_available());
        prop_assert!(!avail.is_busy());
        prop_assert_eq!(avail.into_option(), Some(value));

        let busy: Availability<i32> = Availability::Busy;
        prop_assert!(!busy.is_available());
        prop_assert!(busy.is_busy());
        prop_assert_eq!(busy.into_option(), None);

        prop_assert_eq!(Availability::Available(value).map(|v| v).into_option(), Some(value));
        prop_assert_eq!(Availability::<i32>::Busy.map(|v| v).into_option(), None);

        let lhs = Availability::Available(value)
            .map(|v| v.saturating_add(addend))
            .map(|v| v.saturating_mul(factor))
            .into_option();
        let rhs = Availability::Available(value)
            .map(|v| v.saturating_add(addend).saturating_mul(factor))
            .into_option();
        prop_assert_eq!(lhs, rhs);

        let busy_mapped = Availability::<i32>::Busy
            .map(|v| v.saturating_add(addend))
            .map(|v| v.saturating_mul(factor));
        prop_assert!(busy_mapped.is_busy());
    }

    #[test]
    fn prop_envelope_received_predicates_partition(is_applied in any::<bool>()) {
        let ev = if is_applied {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        prop_assert_eq!(ev.is_applied(), is_applied);
        prop_assert_eq!(ev.is_duplicate(), !is_applied);
        prop_assert_ne!(ev.is_applied(), ev.is_duplicate());
    }

    #[test]
    fn prop_transfer_receipt_outcome_classification_and_rename_invariants(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in 1u8..=254u8,
        source_name in "[a-z0-9._/-]{1,32}",
        dest_name in "[a-z0-9._/-]{1,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&[dest_seed; 32]).public();
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };

        let outcome = receipt.outcome();
        let expected = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };
        prop_assert_eq!(outcome, expected);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let label = outcome.as_str();
        prop_assert!(matches!(label, "copied" | "already_present" | "replaced"));
        match outcome {
            TransferOutcome::Copied => prop_assert_eq!(label, "copied"),
            TransferOutcome::AlreadyPresent => prop_assert_eq!(label, "already_present"),
            TransferOutcome::Replaced => prop_assert_eq!(label, "replaced"),
        }
    }
}
