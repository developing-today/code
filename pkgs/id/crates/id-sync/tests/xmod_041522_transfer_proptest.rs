//! Complementary property-based audit tests for [`id_sync::transfer`].
//!
//! Covers:
//! - Contradictory `(already_present: true, replaced: true)` flag precedence
//!   and `pushed_bytes()` consistency across all 4 boolean states.
//! - Rename detection across empty, Unicode, path-separator, and
//!   `<name>.archive.<unix-ts>` archive-suffix boundary names.
//! - Field-sensitive `PartialEq` / `Eq` / `Clone` invariants across every
//!   [`TransferReceipt`] field.
//! - Postcard wire round-trip and [`expect_ok`] pass-through / error
//!   propagation for the `/iroh-meta/3` transfer conflict pre-check messages.
//! - [`TransferOutcome`] `Debug`, `Hash`, `Copy`, and `as_str()` bijection.
//!
//! Refs #5345, #4975, #4406.

use std::collections::{HashMap, HashSet};

use id_sync::meta_client::expect_ok;
use id_sync::protocol::{META_ALPN, MetaRequest, MetaResponse};
use id_sync::transfer::{TransferOutcome, TransferReceipt};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn endpoint_from(bytes: [u8; 32]) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&bytes).public()
}

proptest! {
    #[test]
    fn prop_transfer_receipt_contradictory_flags_prioritize_already_present_over_replaced(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        source_name in ".{0,48}",
        dest_name in ".{0,48}",
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = endpoint_from(dest_bytes);

        let contradictory = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present: true,
            replaced: true,
        };
        prop_assert_eq!(contradictory.outcome(), TransferOutcome::AlreadyPresent);
        prop_assert_eq!(contradictory.outcome().as_str(), "already_present");
        prop_assert!(!contradictory.pushed_bytes());

        let copied = TransferReceipt {
            already_present: false,
            replaced: false,
            ..contradictory.clone()
        };
        prop_assert_eq!(copied.outcome(), TransferOutcome::Copied);
        prop_assert_eq!(copied.outcome().as_str(), "copied");
        prop_assert!(copied.pushed_bytes());

        let replaced_only = TransferReceipt {
            already_present: false,
            replaced: true,
            ..contradictory.clone()
        };
        prop_assert_eq!(replaced_only.outcome(), TransferOutcome::Replaced);
        prop_assert_eq!(replaced_only.outcome().as_str(), "replaced");
        prop_assert!(replaced_only.pushed_bytes());

        let present_only = TransferReceipt {
            already_present: true,
            replaced: false,
            ..contradictory
        };
        prop_assert_eq!(present_only.outcome(), TransferOutcome::AlreadyPresent);
        prop_assert!(!present_only.pushed_bytes());
    }

    #[test]
    fn prop_transfer_receipt_rename_handles_unicode_archive_and_boundary_names(
        hash_bytes in any::<[u8; 32]>(),
        dest_bytes in any::<[u8; 32]>(),
        base_name in "[^\0]{0,40}",
        unix_ts in any::<u64>(),
        suffix in "[a-zA-Z0-9._/-]{1,12}",
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = endpoint_from(dest_bytes);

        let same = TransferReceipt {
            hash,
            source_name: base_name.clone(),
            dest_name: base_name.clone(),
            dest,
            already_present: false,
            replaced: false,
        };
        prop_assert!(!same.is_renamed());

        let archive_name = format!("{base_name}.archive.{unix_ts}");
        let archived = TransferReceipt {
            dest_name: archive_name,
            replaced: true,
            ..same.clone()
        };
        prop_assert!(archived.is_renamed());

        let extended = TransferReceipt {
            dest_name: format!("{base_name}{suffix}"),
            ..same
        };
        prop_assert!(extended.is_renamed());
    }

    #[test]
    fn prop_transfer_receipt_equality_is_field_sensitive_across_all_fields(
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        dest_a in any::<[u8; 32]>(),
        dest_b in any::<[u8; 32]>(),
        src in "[a-zA-Z0-9._/-]{0,24}",
        dst in "[a-zA-Z0-9._/-]{0,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_a),
            source_name: src.clone(),
            dest_name: dst.clone(),
            dest: endpoint_from(dest_a),
            already_present,
            replaced,
        };

        prop_assert_eq!(receipt.clone(), receipt.clone());

        if hash_a != hash_b {
            let diff_hash = TransferReceipt {
                hash: Hash::from_bytes(hash_b),
                ..receipt.clone()
            };
            prop_assert_ne!(&receipt, &diff_hash);
        }

        if dest_a != dest_b {
            let id_a = endpoint_from(dest_a);
            let id_b = endpoint_from(dest_b);
            if id_a != id_b {
                let diff_dest = TransferReceipt {
                    dest: id_b,
                    ..receipt.clone()
                };
                prop_assert_ne!(&receipt, &diff_dest);
            }
        }

        let diff_src = TransferReceipt {
            source_name: format!("{src}_alt"),
            ..receipt.clone()
        };
        prop_assert_ne!(&receipt, &diff_src);

        let diff_dst = TransferReceipt {
            dest_name: format!("{dst}_alt"),
            ..receipt.clone()
        };
        prop_assert_ne!(&receipt, &diff_dst);

        let diff_present = TransferReceipt {
            already_present: !already_present,
            ..receipt.clone()
        };
        prop_assert_ne!(&receipt, &diff_present);

        let diff_replaced = TransferReceipt {
            replaced: !replaced,
            ..receipt.clone()
        };
        prop_assert_ne!(&receipt, &diff_replaced);
    }

    #[test]
    fn prop_transfer_meta_precheck_get_roundtrip_and_expect_ok(
        filename in ".{0,64}",
        existing_hash in prop::option::of(any::<[u8; 32]>()),
        err_msg in ".{0,64}",
    ) {
        prop_assert_eq!(META_ALPN, b"/iroh-meta/3");

        let req = MetaRequest::Get {
            filename: filename.clone(),
        };
        let encoded_req = postcard::to_allocvec(&req);
        prop_assert!(encoded_req.is_ok());
        if let Ok(bytes) = encoded_req {
            let decoded_req = postcard::from_bytes::<MetaRequest>(&bytes);
            prop_assert!(decoded_req.is_ok());
            if let Ok(MetaRequest::Get { filename: out_name }) = decoded_req {
                prop_assert_eq!(out_name, filename);
            } else {
                prop_assert!(false, "decoded MetaRequest was not MetaRequest::Get");
            }
        }

        let expected_hash = existing_hash.map(Hash::from_bytes);
        let resp = MetaResponse::Get {
            hash: expected_hash,
        };
        let encoded_resp = postcard::to_allocvec(&resp);
        prop_assert!(encoded_resp.is_ok());
        if let Ok(bytes) = encoded_resp {
            let decoded_resp = postcard::from_bytes::<MetaResponse>(&bytes);
            prop_assert!(decoded_resp.is_ok());
            if let Ok(parsed) = decoded_resp {
                let checked = expect_ok(parsed);
                prop_assert!(checked.is_ok());
                if let Ok(MetaResponse::Get { hash: out_hash }) = checked {
                    prop_assert_eq!(out_hash, expected_hash);
                } else {
                    prop_assert!(false, "expect_ok did not preserve MetaResponse::Get");
                }
            }
        }

        let err_resp = MetaResponse::Error {
            message: err_msg.clone(),
        };
        let err_result = expect_ok(err_resp);
        prop_assert!(err_result.is_err());
        if let Err(err) = err_result {
            prop_assert!(err.to_string().contains(&err_msg));
        }
    }

    #[test]
    fn prop_transfer_outcome_debug_hash_and_label_bijection(
        selector in 0u8..3u8,
    ) {
        let all = [
            TransferOutcome::Copied,
            TransferOutcome::AlreadyPresent,
            TransferOutcome::Replaced,
        ];
        let picked = match selector {
            0 => TransferOutcome::Copied,
            1 => TransferOutcome::AlreadyPresent,
            _ => TransferOutcome::Replaced,
        };

        let copied_val: TransferOutcome = picked;
        prop_assert_eq!(picked, copied_val);

        let label = picked.as_str();
        prop_assert!(!label.is_empty());
        prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));

        let debug_repr = format!("{picked:?}");
        prop_assert!(!debug_repr.is_empty());

        let mut map: HashMap<TransferOutcome, &'static str> = HashMap::new();
        let mut labels: HashSet<&'static str> = HashSet::new();
        for variant in all {
            map.insert(variant, variant.as_str());
            labels.insert(variant.as_str());
        }
        prop_assert_eq!(map.len(), 3);
        prop_assert_eq!(labels.len(), 3);
        prop_assert_eq!(map.get(&picked).copied(), Some(label));
    }
}
