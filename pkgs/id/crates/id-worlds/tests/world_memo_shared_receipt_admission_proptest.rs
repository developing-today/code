//! Property-based integration tests for `id_worlds::world_memo_shared`.
//!
//! Covers `value_result` BLAKE3 digest determinism and malformed-key rejection,
//! `shared_key` scope/secret partitioning and 64-char lowercase hex encoding,
//! `sign_value` + `admit_offer` trusted admission vs tampered bytes /
//! ineligible functions / malformed posture refusal, and `audit_offer`
//! dishonest-builder quarantine.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{ReconstructReason, TrustLedger, VerificationPosture};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value, value_result,
};
use proptest::prelude::*;

fn hex_key_from_bytes(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 0x0f)]));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `value_result` returns `Some` with exact BLAKE3 hashes for any valid
    /// 64-character lowercase hex key, and `None` for wrong-length or non-hex
    /// (including uppercase) keys.
    #[test]
    fn prop_value_result_valid_hex_and_bad_key_rejection(
        key_bytes in any::<[u8; 32]>(),
        output in prop::collection::vec(any::<u8>(), 0..=64),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let memo_key = hex_key_from_bytes(&key_bytes);
        let value = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };

        let Some(result) = value_result(&memo_key, &value) else {
            return Err(TestCaseError::fail("valid 64-char lowercase hex key must parse"));
        };
        prop_assert_eq!(result.memo_key, key_bytes);
        prop_assert_eq!(result.output_hash, *blake3::hash(&output).as_bytes());
        prop_assert_eq!(result.next_snapshot_hash, *blake3::hash(&next_snapshot).as_bytes());

        // Shortened key must be rejected.
        prop_assert!(value_result(&memo_key[..63], &value).is_none());
        // Invalid hex character must be rejected.
        let mut bad = memo_key;
        bad.pop();
        bad.push('z');
        prop_assert!(value_result(&bad, &value).is_none());
    }

    /// `shared_key` is deterministic, produces 64 lowercase hex characters,
    /// partitions distinct scopes under the same secret, and rejects malformed
    /// memo keys.
    #[test]
    fn prop_shared_key_scope_partitioning_and_hex_format(
        secret in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        scope_a in "[a-z][a-z0-9-]{1,12}",
        scope_b in "[a-z][a-z0-9-]{1,12}",
    ) {
        let memo_key = hex_key_from_bytes(&key_bytes);
        let Some(k_a1) = shared_key(&secret, &scope_a, &memo_key) else {
            return Err(TestCaseError::fail("shared_key must succeed for valid key"));
        };
        let Some(k_a2) = shared_key(&secret, &scope_a, &memo_key) else {
            return Err(TestCaseError::fail("shared_key must be deterministic"));
        };
        prop_assert_eq!(&k_a1, &k_a2);
        prop_assert_eq!(k_a1.len(), 64);
        prop_assert!(k_a1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let Some(k_b) = shared_key(&secret, &scope_b, &memo_key) else {
            return Err(TestCaseError::fail("shared_key must succeed for scope_b"));
        };
        if scope_a == scope_b {
            prop_assert_eq!(k_a1, k_b);
        } else {
            prop_assert_ne!(k_a1, k_b);
        }
        prop_assert!(shared_key(&secret, &scope_a, "not-a-valid-key").is_none());
    }

    /// `sign_value` + `admit_offer` serves matching bytes signed by a trusted
    /// builder, reconstructs on tampered output bytes, and refuses ineligible
    /// functions, malformed keys, or invalid quorum postures.
    #[test]
    fn prop_admit_offer_serve_tamper_and_refusal_paths(
        builder_seed in any::<u8>(),
        key_bytes in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        output in prop::collection::vec(any::<u8>(), 1..=48),
        snapshot in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let signing_key = SigningKey::from_bytes(&[builder_seed; 32]);
        let verifying_bytes = signing_key.verifying_key().to_bytes();
        let memo_key = hex_key_from_bytes(&key_bytes);
        let value = MemoValue {
            output: output.clone(),
            next_snapshot: snapshot.clone(),
        };

        let Some(receipt) = sign_value(&signing_key, &memo_key, &value) else {
            return Err(TestCaseError::fail("sign_value must succeed for valid key"));
        };
        let offer = SharedMemoOffer {
            value,
            receipts: vec![receipt.clone()],
        };
        let pure = MemoEligibility::new(true, Vec::<String>::new());
        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([verifying_bytes]),
            spot_check_per_mille: 0,
        };
        let ledger = TrustLedger::new();

        prop_assert_eq!(
            admit_offer(&pure, &posture, &ledger, &audit_seed, &memo_key, &offer),
            SharedAdmission::Serve {
                vouched_by: vec![verifying_bytes],
            },
        );

        // Tampering with offered output bytes invalidates receipt matching.
        let mut tampered_output = output;
        tampered_output[0] ^= 0xff;
        let tampered_offer = SharedMemoOffer {
            value: MemoValue {
                output: tampered_output,
                next_snapshot: snapshot,
            },
            receipts: vec![receipt],
        };
        prop_assert_eq!(
            admit_offer(&pure, &posture, &ledger, &audit_seed, &memo_key, &tampered_offer),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt),
        );

        // Ineligible function (non-pure or holding a grant) is refused.
        let granted = MemoEligibility::new(true, ["net".to_owned()]);
        prop_assert_eq!(
            admit_offer(&granted, &posture, &ledger, &audit_seed, &memo_key, &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible),
        );

        // Malformed memo key is refused.
        prop_assert_eq!(
            admit_offer(&pure, &posture, &ledger, &audit_seed, "bad-key", &offer),
            SharedAdmission::Refuse(RefuseReason::BadKey),
        );

        // Malformed quorum posture (k = 0) is refused.
        let bad_posture = VerificationPosture::Quorum {
            k: 0,
            builders: BTreeSet::new(),
        };
        prop_assert_eq!(
            admit_offer(&pure, &bad_posture, &ledger, &audit_seed, &memo_key, &offer),
            SharedAdmission::Refuse(RefuseReason::BadPosture),
        );
    }

    /// `audit_offer` quarantines a builder whose signed receipt disagrees with
    /// the locally recomputed `MemoValue`, preventing subsequent admission of
    /// that builder's offers.
    #[test]
    fn prop_audit_offer_quarantines_dishonest_builder(
        builder_seed in any::<u8>(),
        key_bytes in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        claimed_out in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let signing_key = SigningKey::from_bytes(&[builder_seed; 32]);
        let verifying_bytes = signing_key.verifying_key().to_bytes();
        let memo_key = hex_key_from_bytes(&key_bytes);

        let lie = MemoValue {
            output: claimed_out.clone(),
            next_snapshot: b"snap".to_vec(),
        };
        let mut truth_out = claimed_out;
        truth_out[0] ^= 0x01;
        let truth = MemoValue {
            output: truth_out,
            next_snapshot: b"snap".to_vec(),
        };

        let Some(receipt) = sign_value(&signing_key, &memo_key, &lie) else {
            return Err(TestCaseError::fail("sign_value must succeed"));
        };
        let offer = SharedMemoOffer {
            value: lie,
            receipts: vec![receipt],
        };
        let pure = MemoEligibility::new(true, Vec::<String>::new());
        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([verifying_bytes]),
            spot_check_per_mille: 0,
        };
        let mut ledger = TrustLedger::new();

        let Some(outcome) = audit_offer(&mut ledger, &memo_key, &truth, &offer) else {
            return Err(TestCaseError::fail("audit_offer must succeed for valid key"));
        };
        prop_assert_eq!(outcome.quarantined.len(), 1);
        prop_assert_eq!(
            admit_offer(&pure, &posture, &ledger, &audit_seed, &memo_key, &offer),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt),
        );
        prop_assert!(audit_offer(&mut ledger, "bad-key", &truth, &offer).is_none());
    }
}
