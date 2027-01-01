//! Property-based tests for `id_worlds::world_memo_shared`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{ReconstructReason, TrustLedger, VerificationPosture};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value, value_result,
};
use proptest::prelude::*;

fn to_lower_hex(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn pure_eligibility() -> MemoEligibility {
    MemoEligibility::new(true, Vec::<String>::new())
}

fn trusted_posture(verifying_key: [u8; 32]) -> VerificationPosture {
    VerificationPosture::TrustedBuilder {
        builders: BTreeSet::from([verifying_key]),
        spot_check_per_mille: 0,
    }
}

fn malformed_posture() -> VerificationPosture {
    VerificationPosture::Quorum {
        k: 0,
        builders: BTreeSet::new(),
    }
}

proptest! {
    #[test]
    fn value_result_is_deterministic_and_tracks_blake3_hashes(
        key_bytes in any::<[u8; 32]>(),
        output in prop::collection::vec(any::<u8>(), 0..64),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..64),
        extra_byte in any::<u8>(),
    ) {
        let key_hex = to_lower_hex(key_bytes);
        let value = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };

        let Some(first) = value_result(&key_hex, &value) else {
            return Err(TestCaseError::fail("valid 64-char lowercase hex key should parse"));
        };
        let Some(second) = value_result(&key_hex, &value) else {
            return Err(TestCaseError::fail("value_result should be deterministic"));
        };
        prop_assert_eq!(first, second);
        prop_assert_eq!(first.memo_key, key_bytes);
        prop_assert_eq!(first.output_hash, *blake3::hash(&output).as_bytes());
        prop_assert_eq!(first.next_snapshot_hash, *blake3::hash(&next_snapshot).as_bytes());

        // Changing output changes output_hash while keeping memo_key and next_snapshot_hash.
        let mut alt_output = output;
        alt_output.push(extra_byte);
        let alt_val = MemoValue {
            output: alt_output,
            next_snapshot,
        };
        let Some(alt_res) = value_result(&key_hex, &alt_val) else {
            return Err(TestCaseError::fail("valid key should parse for altered payload"));
        };
        prop_assert_ne!(alt_res.output_hash, first.output_hash);
        prop_assert_eq!(alt_res.next_snapshot_hash, first.next_snapshot_hash);

        // Wrong length and uppercase hex keys are rejected.
        prop_assert!(value_result(&key_hex[..63], &value).is_none());
        let upper = key_hex.to_ascii_uppercase();
        if upper != key_hex {
            prop_assert!(value_result(&upper, &value).is_none());
        }
    }

    #[test]
    fn shared_key_partitions_by_secret_and_scope(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        scope_a in "[a-z0-9_-]{1,16}",
        scope_b in "[a-z0-9_-]{1,16}",
        key_bytes in any::<[u8; 32]>(),
    ) {
        let raw_key = to_lower_hex(key_bytes);
        let Some(part_a) = shared_key(&secret_a, &scope_a, &raw_key) else {
            return Err(TestCaseError::fail("valid hex key should partition"));
        };
        prop_assert_eq!(part_a.len(), 64);
        prop_assert!(part_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(shared_key(&secret_a, &scope_a, &raw_key), Some(part_a.clone()));
        prop_assert_ne!(part_a.as_str(), raw_key.as_str());

        if scope_a != scope_b {
            let Some(part_other_scope) = shared_key(&secret_a, &scope_b, &raw_key) else {
                return Err(TestCaseError::fail("valid hex key should partition for scope_b"));
            };
            prop_assert_ne!(part_a.as_str(), part_other_scope.as_str());
        }
        if secret_a != secret_b {
            let Some(part_other_secret) = shared_key(&secret_b, &scope_a, &raw_key) else {
                return Err(TestCaseError::fail("valid hex key should partition for secret_b"));
            };
            prop_assert_ne!(part_a.as_str(), part_other_secret.as_str());
        }
    }

    #[test]
    fn admit_offer_enforces_refusal_precedence_and_serves_trusted_receipt(
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        output in prop::collection::vec(any::<u8>(), 0..64),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..64),
        grant_name in "[a-z]{1,12}",
    ) {
        let key_hex = to_lower_hex(key_bytes);
        let signing_key = SigningKey::from_bytes(&builder_seed);
        let verifying_key = signing_key.verifying_key().to_bytes();
        let value = MemoValue {
            output,
            next_snapshot,
        };
        let Some(receipt) = sign_value(&signing_key, &key_hex, &value) else {
            return Err(TestCaseError::fail("valid key should sign"));
        };
        let offer = SharedMemoOffer {
            value,
            receipts: vec![receipt],
        };
        let ledger = TrustLedger::new();

        // Precedence 1: Ineligible beats BadKey and BadPosture.
        let impure = MemoEligibility::new(false, Vec::<String>::new());
        prop_assert_eq!(
            admit_offer(&impure, &malformed_posture(), &ledger, &audit_seed, "bad", &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );
        let granted = MemoEligibility::new(true, [grant_name]);
        prop_assert_eq!(
            admit_offer(&granted, &malformed_posture(), &ledger, &audit_seed, "bad", &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );

        // Precedence 2: BadKey beats BadPosture.
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &malformed_posture(),
                &ledger,
                &audit_seed,
                "not-a-64-char-hex-key",
                &offer
            ),
            SharedAdmission::Refuse(RefuseReason::BadKey)
        );

        // Precedence 3: BadPosture is reported when eligible and key is valid.
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &malformed_posture(),
                &ledger,
                &audit_seed,
                &key_hex,
                &offer
            ),
            SharedAdmission::Refuse(RefuseReason::BadPosture)
        );

        // Valid eligible offer signed by a trusted builder is served.
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &trusted_posture(verifying_key),
                &ledger,
                &audit_seed,
                &key_hex,
                &offer
            ),
            SharedAdmission::Serve {
                vouched_by: vec![verifying_key],
            }
        );
    }

    #[test]
    fn admit_offer_reconstructs_when_offered_bytes_differ_from_receipt(
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        output in prop::collection::vec(any::<u8>(), 0..48),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..48),
        tamper_snapshot in any::<bool>(),
        extra_byte in any::<u8>(),
    ) {
        let key_hex = to_lower_hex(key_bytes);
        let signing_key = SigningKey::from_bytes(&builder_seed);
        let verifying_key = signing_key.verifying_key().to_bytes();
        let signed_value = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };
        let Some(receipt) = sign_value(&signing_key, &key_hex, &signed_value) else {
            return Err(TestCaseError::fail("valid key should sign"));
        };

        let mut tampered_output = output;
        let mut tampered_snapshot = next_snapshot;
        if tamper_snapshot {
            tampered_snapshot.push(extra_byte);
        } else {
            tampered_output.push(extra_byte);
        }

        let swapped_offer = SharedMemoOffer {
            value: MemoValue {
                output: tampered_output,
                next_snapshot: tampered_snapshot,
            },
            receipts: vec![receipt],
        };

        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &trusted_posture(verifying_key),
                &TrustLedger::new(),
                &audit_seed,
                &key_hex,
                &swapped_offer
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    #[test]
    fn audit_offer_quarantines_lying_builder_and_blocks_subsequent_serve(
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        truth_output in prop::collection::vec(any::<u8>(), 0..48),
        truth_snapshot in prop::collection::vec(any::<u8>(), 0..48),
        lie_extra in any::<u8>(),
    ) {
        let key_hex = to_lower_hex(key_bytes);
        let signing_key = SigningKey::from_bytes(&builder_seed);
        let verifying_key = signing_key.verifying_key().to_bytes();
        let posture = trusted_posture(verifying_key);

        let truth = MemoValue {
            output: truth_output.clone(),
            next_snapshot: truth_snapshot.clone(),
        };
        let mut lie_output = truth_output;
        lie_output.push(lie_extra);
        let lie = MemoValue {
            output: lie_output,
            next_snapshot: truth_snapshot,
        };

        let Some(lie_receipt) = sign_value(&signing_key, &key_hex, &lie) else {
            return Err(TestCaseError::fail("valid key should sign lie"));
        };
        let lie_offer = SharedMemoOffer {
            value: lie,
            receipts: vec![lie_receipt],
        };

        let mut ledger = TrustLedger::new();
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &posture, &ledger, &audit_seed, &key_hex, &lie_offer),
            SharedAdmission::Serve {
                vouched_by: vec![verifying_key],
            }
        );

        // Malformed key returns None without quarantining.
        prop_assert!(audit_offer(&mut ledger, "bad-key", &truth, &lie_offer).is_none());

        let Some(outcome) = audit_offer(&mut ledger, &key_hex, &truth, &lie_offer) else {
            return Err(TestCaseError::fail("audit_offer should accept valid hex key"));
        };
        prop_assert_eq!(outcome.quarantined.len(), 1);

        // Once quarantined, the same offer is no longer served.
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &posture, &ledger, &audit_seed, &key_hex, &lie_offer),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }
}
