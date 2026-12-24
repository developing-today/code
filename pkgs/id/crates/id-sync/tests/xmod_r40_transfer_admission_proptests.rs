//! Run 40 cross-module property-based tests for `transfer` and `admission` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use id_sync::transfer::TransferReceipt;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `TransferReceipt` preserves hash, endpoint, names, and idempotency flags
    /// and formats cleanly with `Debug`.
    #[test]
    fn transfer_receipt_field_preservation_and_debug_invariants(
        hash_bytes in prop::array::uniform32(any::<u8>()),
        key_seed in prop::array::uniform32(any::<u8>()),
        source_name in "[a-zA-Z0-9._/-]{1,32}",
        dest_name in "[a-zA-Z0-9._/-]{1,32}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = iroh_blobs::Hash::from_bytes(hash_bytes);
        let dest = iroh::SecretKey::from_bytes(&key_seed).public();
        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };

        prop_assert_eq!(receipt.hash, hash);
        prop_assert_eq!(receipt.source_name.as_str(), source_name.as_str());
        prop_assert_eq!(receipt.dest_name.as_str(), dest_name.as_str());
        prop_assert_eq!(receipt.dest, dest);
        prop_assert_eq!(receipt.already_present, already_present);
        prop_assert_eq!(receipt.replaced, replaced);
        prop_assert!(format!("{receipt:?}").contains("TransferReceipt"), "condition must hold");
    }

    /// `admission` domain constants stay distinct and non-empty, and
    /// `BridgeBatchAdmission::memory` initializes cleanly for arbitrary binding IDs.
    #[test]
    fn admission_domain_constants_and_bridge_batch_admission_memory_invariants(
        binding_id in "[a-z0-9_-]{1,24}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id, Arc::clone(&revocations));
        // `BridgeBatchAdmission` no longer implements `Debug`; clean
        // construction via `memory` is the invariant asserted here.
        let _ = &admission;
    }
}
