//! Property-based tests for [`id_sync::transfer`] public receipt and outcome
//! invariants (Run 216 audit, Refs #5345 #4975).
//!
//! Covers:
//! - [`TransferOutcome::as_str`] injectivity and exact `snake_case` labels
//!   across all three variants;
//! - [`TransferReceipt::outcome`], [`TransferReceipt::pushed_bytes`], and
//!   [`TransferReceipt::is_renamed`] across arbitrary hashes, endpoints,
//!   filenames, and all four `(already_present, replaced)` boolean states;
//! - Exact precedence when both `already_present` and `replaced` are set
//!   (`AlreadyPresent` wins and `pushed_bytes()` is `false`);
//! - Boundary hashes (`[0u8; 32]`, `[0xFFu8; 32]`) and empty/UTF-8 names.

use std::collections::BTreeSet;

use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

const ALL_OUTCOMES: [TransferOutcome; 3] = [
    TransferOutcome::Copied,
    TransferOutcome::AlreadyPresent,
    TransferOutcome::Replaced,
];

fn outcome_strategy() -> impl Strategy<Value = TransferOutcome> {
    prop::sample::select(&ALL_OUTCOMES[..])
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Every `TransferOutcome` maps to a unique non-empty lowercase ASCII
    /// `snake_case` label via `as_str()`.
    #[test]
    fn transfer_outcome_as_str_is_injective_and_snake_case(outcome in outcome_strategy()) {
        let label = outcome.as_str();
        prop_assert!(!label.is_empty());
        prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));

        let labels: BTreeSet<&'static str> = ALL_OUTCOMES.iter().map(|o| o.as_str()).collect();
        prop_assert_eq!(labels.len(), ALL_OUTCOMES.len());

        match outcome {
            TransferOutcome::Copied => prop_assert_eq!(label, "copied"),
            TransferOutcome::AlreadyPresent => prop_assert_eq!(label, "already_present"),
            TransferOutcome::Replaced => prop_assert_eq!(label, "replaced"),
        }
    }

    /// `TransferReceipt::outcome`, `pushed_bytes`, and `is_renamed` satisfy
    /// their exact decision table across all flag combinations and arbitrary
    /// hashes, endpoints, and filenames.
    #[test]
    fn transfer_receipt_predicates_match_decision_table(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".*",
        dest_name in ".*",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&dest_bytes).public();
        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };

        let expected_outcome = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };

        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            !matches!(receipt.outcome(), TransferOutcome::AlreadyPresent)
        );
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        // Equality and cloning preserve all fields and predicates.
        let cloned = receipt.clone();
        prop_assert_eq!(&cloned, &receipt);
        prop_assert_eq!(cloned.outcome(), receipt.outcome());
        prop_assert_eq!(cloned.pushed_bytes(), receipt.pushed_bytes());
        prop_assert_eq!(cloned.is_renamed(), receipt.is_renamed());
    }

    /// Same-name receipts are never reported as renamed, even for empty or
    /// multi-byte UTF-8 names and boundary hashes.
    #[test]
    fn identical_source_and_dest_name_is_never_renamed(
        name in ".*",
        boundary_ff in any::<bool>(),
        dest_bytes in any::<[u8; 32]>(),
    ) {
        let hash = Hash::from_bytes(if boundary_ff { [0xFFu8; 32] } else { [0u8; 32] });
        let dest = SecretKey::from_bytes(&dest_bytes).public();
        let receipt = TransferReceipt {
            hash,
            source_name: name.clone(),
            dest_name: name,
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert!(!receipt.is_renamed());
        prop_assert_eq!(receipt.outcome(), TransferOutcome::Copied);
        prop_assert!(receipt.pushed_bytes());
    }
}
