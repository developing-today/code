//! Property-based audit suite for `id_sync::meta_client` and `id_sync::transfer`
//! (#4406, #25105).
//!
//! Covers `expect_ok` error/passthrough semantics, `capped_response_error`
//! bound reporting, `TransferOutcome::as_str` injectivity, and
//! `TransferReceipt` outcome/push/rename invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh::endpoint::ReadToEndError;
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_ok_meta_response() -> impl Strategy<Value = MetaResponse> {
    prop_oneof![
        any::<bool>().prop_map(|success| MetaResponse::Put { success }),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..32)).prop_map(|opt| {
            MetaResponse::Get {
                hash: opt.map(|b| Hash::new(&b)),
            }
        }),
        any::<bool>().prop_map(|success| MetaResponse::Delete { success }),
        any::<bool>().prop_map(|success| MetaResponse::Rename { success }),
        any::<bool>().prop_map(|success| MetaResponse::Copy { success }),
        any::<bool>().prop_map(|success| MetaResponse::SetTag { success }),
        (any::<bool>(), 0u32..=8)
            .prop_map(|(success, deleted)| MetaResponse::DelTag { success, deleted }),
    ]
}

proptest! {
    #[test]
    fn expect_ok_turns_error_variant_into_err_preserving_message(
        message in "[ -~]{0,128}",
    ) {
        let err = expect_ok(MetaResponse::Error {
            message: message.clone(),
        })
        .unwrap_err();
        prop_assert_eq!(err.to_string(), message);
    }

    #[test]
    fn expect_ok_passes_non_error_responses_through_unchanged(
        resp in arb_ok_meta_response(),
    ) {
        let expected_debug = format!("{resp:?}");
        let ok = expect_ok(resp).unwrap();
        prop_assert_eq!(format!("{ok:?}"), expected_debug);
    }

    #[test]
    fn transfer_receipt_outcome_push_and_rename_invariants(
        payload in prop::collection::vec(any::<u8>(), 0..64),
        dest_seed in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{0,48}",
        dest_name in "[a-zA-Z0-9._/-]{0,48}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&dest_seed).public();
        let hash = Hash::new(&payload);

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
            receipt.outcome() == TransferOutcome::AlreadyPresent,
            !receipt.pushed_bytes()
        );
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        // Swapping source and destination names preserves is_renamed symmetry.
        let swapped = TransferReceipt {
            source_name: dest_name,
            dest_name: source_name,
            ..receipt
        };
        prop_assert_eq!(swapped.is_renamed(), swapped.source_name != swapped.dest_name);
    }

    #[test]
    fn transfer_receipt_identical_names_are_never_renamed(
        name in ".*",
        seed in any::<[u8; 32]>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::new(name.as_bytes()),
            source_name: name.clone(),
            dest_name: name,
            dest: SecretKey::from_bytes(&seed).public(),
            already_present: false,
            replaced: false,
        };
        prop_assert!(!receipt.is_renamed());
        prop_assert_eq!(receipt.outcome(), TransferOutcome::Copied);
        prop_assert!(receipt.pushed_bytes());
    }
}

#[test]
fn meta_client_constants_and_capped_response_error_formatting() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    let msg = err.to_string();
    assert!(msg.contains(&MAX_RESPONSE_BYTES.to_string()));
    assert!(msg.contains("response too large"));
}

#[test]
fn transfer_outcome_as_str_is_injective_and_stable() {
    let all = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let labels: BTreeSet<&str> = all.iter().map(|o| o.as_str()).collect();
    assert_eq!(labels.len(), all.len());
    assert_eq!(TransferOutcome::Copied.as_str(), "copied");
    assert_eq!(TransferOutcome::AlreadyPresent.as_str(), "already_present");
    assert_eq!(TransferOutcome::Replaced.as_str(), "replaced");
}
