//! Property-based audit suite for `id_sync::transfer` (`Refs #5345`, `Refs #4975`, `Refs #4406`).
//!
//! Run 274 (`id-sync-audit-143717-transfer-v1`):
//! - `TransferOutcome::as_str` bijective lowercase snake-case label mapping and
//!   `Eq`/`Hash`/`Copy` invariants.
//! - `TransferReceipt::outcome()` exhaustive 4-state `(already_present, replaced)`
//!   classification, including `AlreadyPresent` precedence when both flags are set.
//! - `TransferReceipt::pushed_bytes()` equivalence with
//!   `outcome() != TransferOutcome::AlreadyPresent` and `!already_present`.
//! - `TransferReceipt::is_renamed()` exact string inequality across arbitrary
//!   UTF-8, case, whitespace, and Unicode source/destination names.
//! - `TransferReceipt` field-level `PartialEq`/`Clone`/`Debug` sensitivity.
//! - Alignment with `MetaRequest::Get` and `MetaResponse::Send` wire framing
//!   (`postcard::to_allocvec` + `decode_meta_exact` + trailing-byte rejection).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::HashSet;

use id_sync::protocol::{MetaRequest, MetaResponse, decode_meta_exact};
use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn endpoint_from(bytes: [u8; 32]) -> EndpointId {
    SecretKey::from_bytes(&bytes).public()
}

fn arb_outcome() -> impl Strategy<Value = TransferOutcome> {
    prop_oneof![
        Just(TransferOutcome::Copied),
        Just(TransferOutcome::AlreadyPresent),
        Just(TransferOutcome::Replaced),
    ]
}

fn arb_receipt() -> impl Strategy<Value = TransferReceipt> {
    (
        any::<[u8; 32]>(),
        ".{0,64}",
        ".{0,64}",
        any::<[u8; 32]>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(hash_bytes, source_name, dest_name, dest_secret, already_present, replaced)| {
                TransferReceipt {
                    hash: Hash::from_bytes(hash_bytes),
                    source_name,
                    dest_name,
                    dest: endpoint_from(dest_secret),
                    already_present,
                    replaced,
                }
            },
        )
}

#[test]
fn transfer_outcome_as_str_labels_are_distinct_lowercase_ascii() {
    let all = [
        TransferOutcome::Copied,
        TransferOutcome::AlreadyPresent,
        TransferOutcome::Replaced,
    ];
    let mut labels = HashSet::new();
    let mut variants = HashSet::new();
    for outcome in all {
        let label = outcome.as_str();
        assert!(!label.is_empty());
        assert!(
            label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_')
        );
        assert!(labels.insert(label));
        assert!(variants.insert(outcome));
    }
    assert_eq!(TransferOutcome::Copied.as_str(), "copied");
    assert_eq!(TransferOutcome::AlreadyPresent.as_str(), "already_present");
    assert_eq!(TransferOutcome::Replaced.as_str(), "replaced");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_transfer_outcome_label_is_injective_and_stable(
        a in arb_outcome(),
        b in arb_outcome(),
    ) {
        prop_assert_eq!(a == b, a.as_str() == b.as_str());
        let copy_a = a;
        prop_assert_eq!(copy_a, a);
        prop_assert_eq!(copy_a.as_str(), a.as_str());
    }

    #[test]
    fn prop_receipt_outcome_and_pushed_bytes_truth_table(receipt in arb_receipt()) {
        let expected_outcome = match (receipt.already_present, receipt.replaced) {
            (true, _) => TransferOutcome::AlreadyPresent,
            (false, true) => TransferOutcome::Replaced,
            (false, false) => TransferOutcome::Copied,
        };
        prop_assert_eq!(receipt.outcome(), expected_outcome);
        prop_assert_eq!(receipt.pushed_bytes(), !receipt.already_present);
        prop_assert_eq!(
            receipt.pushed_bytes(),
            receipt.outcome() != TransferOutcome::AlreadyPresent
        );
    }

    #[test]
    fn prop_receipt_is_renamed_matches_exact_name_inequality(
        hash_bytes in any::<[u8; 32]>(),
        dest_secret in any::<[u8; 32]>(),
        name_a in ".{0,64}",
        name_b in ".{0,64}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = endpoint_from(dest_secret);
        let hash = Hash::from_bytes(hash_bytes);

        let same = TransferReceipt {
            hash,
            source_name: name_a.clone(),
            dest_name: name_a.clone(),
            dest,
            already_present,
            replaced,
        };
        prop_assert!(!same.is_renamed());

        let pair = TransferReceipt {
            hash,
            source_name: name_a.clone(),
            dest_name: name_b.clone(),
            dest,
            already_present,
            replaced,
        };
        prop_assert_eq!(pair.is_renamed(), name_a != name_b);
    }

    #[test]
    fn prop_receipt_equality_is_sensitive_to_every_field(
        receipt in arb_receipt(),
        flip_mask in 1_u8..=u8::MAX,
        field_idx in 0_u8..=5_u8,
    ) {
        let cloned = receipt.clone();
        prop_assert_eq!(&cloned, &receipt);
        prop_assert_eq!(format!("{cloned:?}"), format!("{receipt:?}"));

        let mut mutated = receipt.clone();
        match field_idx {
            0 => {
                let mut bytes = *mutated.hash.as_bytes();
                bytes[0] ^= flip_mask;
                mutated.hash = Hash::from_bytes(bytes);
            }
            1 => {
                mutated.source_name.push('x');
            }
            2 => {
                mutated.dest_name.push('y');
            }
            3 => {
                let alt = endpoint_from([flip_mask; 32]);
                prop_assume!(alt != mutated.dest);
                mutated.dest = alt;
            }
            4 => {
                mutated.already_present = !mutated.already_present;
            }
            _ => {
                mutated.replaced = !mutated.replaced;
            }
        }
        prop_assert_ne!(mutated, receipt);
    }

    #[test]
    fn prop_transfer_protocol_get_and_send_wire_roundtrip_and_trailing_rejection(
        receipt in arb_receipt(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        // Conflict pre-check request (`MetaRequest::Get`) wire framing.
        let get_req = MetaRequest::Get {
            filename: receipt.dest_name.clone(),
        };
        let Ok(get_bytes) = postcard::to_allocvec(&get_req) else {
            return Err(TestCaseError::fail("encode MetaRequest::Get failed"));
        };
        let Ok(MetaRequest::Get { filename }) = decode_meta_exact::<MetaRequest>(&get_bytes) else {
            return Err(TestCaseError::fail("decode MetaRequest::Get failed"));
        };
        prop_assert_eq!(filename, receipt.dest_name.clone());

        let mut get_trailing = get_bytes;
        get_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_meta_exact::<MetaRequest>(&get_trailing).is_err());

        // Transfer completion response (`MetaResponse::Send`) wire framing.
        let send_resp = MetaResponse::Send {
            hash: receipt.hash,
            name: receipt.dest_name.clone(),
            dest: receipt.dest,
            already_present: receipt.already_present,
            replaced: receipt.replaced,
        };
        let Ok(send_bytes) = postcard::to_allocvec(&send_resp) else {
            return Err(TestCaseError::fail("encode MetaResponse::Send failed"));
        };
        let Ok(MetaResponse::Send {
            hash,
            name,
            dest,
            already_present,
            replaced,
        }) = decode_meta_exact::<MetaResponse>(&send_bytes)
        else {
            return Err(TestCaseError::fail("decode MetaResponse::Send failed"));
        };
        prop_assert_eq!(hash, receipt.hash);
        prop_assert_eq!(name, receipt.dest_name);
        prop_assert_eq!(dest, receipt.dest);
        prop_assert_eq!(already_present, receipt.already_present);
        prop_assert_eq!(replaced, receipt.replaced);

        let mut send_trailing = send_bytes;
        send_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_meta_exact::<MetaResponse>(&send_trailing).is_err());
    }
}
