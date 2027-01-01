//! Property-based audit tests for `id-sync` `transfer` (`src/transfer.rs`,
//! Run 239, `2027-01-01T03:40:16Z`, Refs #5345, #4975).
//!
//! Covers `TransferReceipt` outcome classification precedence, `pushed_bytes`
//! invariant, `TransferOutcome::as_str` stability and uniqueness, `is_renamed`
//! boundary/symmetry behavior, single-field equality sensitivity, and the
//! `MetaRequest`/`MetaResponse` postcard wire framing used by `send_file`'s
//! conflict pre-check and registration path.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_sync::protocol::{MetaRequest, MetaResponse};
use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-zA-Z0-9._/-]{1,32}",
        "[a-z]{1,8}\\.archive\\.[0-9]{1,10}",
        ".{0,48}",
    ]
}

proptest! {
    /// `TransferReceipt::outcome` forms a complete 3-way partition with
    /// `already_present` taking precedence over `replaced`, and `pushed_bytes`
    /// is true iff the outcome is `Copied` or `Replaced`.
    #[test]
    fn receipt_outcome_partition_and_pushed_bytes_contract(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in name_strategy(),
        dest_name in name_strategy(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name,
            dest_name,
            dest: SecretKey::from_bytes(&dest_seed).public(),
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
        prop_assert_eq!(
            receipt.pushed_bytes(),
            matches!(outcome, TransferOutcome::Copied | TransferOutcome::Replaced)
        );
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);

        let label = outcome.as_str();
        prop_assert!(!label.is_empty());
        prop_assert!(
            label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            "outcome label must be lowercase ASCII snake_case: {label:?}"
        );
    }

    /// `TransferReceipt::is_renamed` matches exact string inequality, is
    /// invariant under swapping `source_name` and `dest_name`, and is always
    /// false when both names are identical.
    #[test]
    fn receipt_is_renamed_symmetry_and_identity(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in name_strategy(),
        dest_name in name_strategy(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&dest_seed).public();

        let forward = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        let swapped = TransferReceipt {
            hash,
            source_name: dest_name.clone(),
            dest_name: source_name.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        let same_name = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: source_name.clone(),
            dest,
            already_present: false,
            replaced: false,
        };

        prop_assert_eq!(forward.is_renamed(), source_name != dest_name);
        prop_assert_eq!(forward.is_renamed(), swapped.is_renamed());
        prop_assert!(!same_name.is_renamed());
    }

    /// `TransferReceipt` equality is reflexive and sensitive to changes in
    /// every individual struct field.
    #[test]
    fn receipt_equality_is_sensitive_to_every_field(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,24}",
        dest_name in "[a-z0-9._-]{1,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let base = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest: SecretKey::from_bytes(&dest_seed).public(),
            already_present,
            replaced,
        };
        prop_assert_eq!(&base, &base.clone());
        // Hoisted: captured format args cannot expand inside `prop_assert!`.
        let base_debug = format!("{base:?}");
        prop_assert!(!base_debug.is_empty());

        let mut flipped_hash = hash_bytes;
        flipped_hash[0] ^= 0x01;
        let diff_hash = TransferReceipt {
            hash: Hash::from_bytes(flipped_hash),
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_hash);

        let mut flipped_seed = dest_seed;
        flipped_seed[0] ^= 0x01;
        let diff_dest_id = SecretKey::from_bytes(&flipped_seed).public();
        if diff_dest_id != base.dest {
            let diff_dest = TransferReceipt {
                dest: diff_dest_id,
                ..base.clone()
            };
            prop_assert_ne!(&base, &diff_dest);
        }

        let diff_source = TransferReceipt {
            source_name: format!("{source_name}_x"),
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_source);

        let diff_dest_name = TransferReceipt {
            dest_name: format!("{dest_name}_y"),
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_dest_name);

        let diff_present = TransferReceipt {
            already_present: !already_present,
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_present);

        let diff_replaced = TransferReceipt {
            replaced: !replaced,
            ..base.clone()
        };
        prop_assert_ne!(&base, &diff_replaced);
    }

    /// `MetaRequest::Get` and `MetaResponse::Get` used by `send_file`'s
    /// conflict pre-check round-trip losslessly through postcard framing.
    #[test]
    fn transfer_precheck_meta_get_postcard_round_trip(
        dest_name in name_strategy(),
        existing_bytes in proptest::option::of(any::<[u8; 32]>()),
    ) {
        let req = MetaRequest::Get {
            filename: dest_name.clone(),
        };
        let req_bytes = postcard::to_allocvec(&req).unwrap();
        let decoded_req: MetaRequest = postcard::from_bytes(&req_bytes).unwrap();
        match decoded_req {
            MetaRequest::Get { filename } => prop_assert_eq!(filename, dest_name),
            other => prop_assert!(false, "expected MetaRequest::Get, got {other:?}"),
        }

        let existing_hash = existing_bytes.map(Hash::from_bytes);
        let resp = MetaResponse::Get {
            hash: existing_hash,
        };
        let resp_bytes = postcard::to_allocvec(&resp).unwrap();
        let decoded_resp: MetaResponse = postcard::from_bytes(&resp_bytes).unwrap();
        match decoded_resp {
            MetaResponse::Get { hash } => prop_assert_eq!(hash, existing_hash),
            other => prop_assert!(false, "expected MetaResponse::Get, got {other:?}"),
        }
    }

    /// `MetaRequest::Put` and `MetaResponse::Put` round-trip through postcard,
    /// and strict prefix truncations of `MetaRequest::Put` fail cleanly.
    #[test]
    fn transfer_put_meta_wire_round_trip_and_truncation_rejection(
        dest_name in "[a-zA-Z0-9._/-]{1,32}",
        hash_bytes in any::<[u8; 32]>(),
        success in any::<bool>(),
        cut_seed in any::<usize>(),
    ) {
        let expected_hash = Hash::from_bytes(hash_bytes);
        let put_req = MetaRequest::Put {
            filename: dest_name.clone(),
            hash: expected_hash,
        };
        let encoded = postcard::to_allocvec(&put_req).unwrap();
        let decoded: MetaRequest = postcard::from_bytes(&encoded).unwrap();
        match decoded {
            MetaRequest::Put { filename, hash } => {
                prop_assert_eq!(filename, dest_name);
                prop_assert_eq!(hash, expected_hash);
            }
            other => prop_assert!(false, "expected MetaRequest::Put, got {other:?}"),
        }

        let cut = cut_seed % encoded.len();
        prop_assert!(postcard::from_bytes::<MetaRequest>(&encoded[..cut]).is_err());

        let put_resp = MetaResponse::Put { success };
        let resp_encoded = postcard::to_allocvec(&put_resp).unwrap();
        let decoded_resp: MetaResponse = postcard::from_bytes(&resp_encoded).unwrap();
        match decoded_resp {
            MetaResponse::Put { success: got } => prop_assert_eq!(got, success),
            other => prop_assert!(false, "expected MetaResponse::Put, got {other:?}"),
        }
    }
}

#[test]
fn transfer_outcome_variants_have_unique_labels_and_hash_keys() {
    let all = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let outcome_set: HashSet<TransferOutcome> = all.into_iter().collect();
    assert_eq!(outcome_set.len(), 3);

    let label_set: HashSet<&'static str> = all.into_iter().map(TransferOutcome::as_str).collect();
    assert_eq!(label_set.len(), 3);
    assert!(label_set.contains("copied"));
    assert!(label_set.contains("already_present"));
    assert!(label_set.contains("replaced"));
}
