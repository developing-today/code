//! Property-based tests for `id_worlds::world_memo_shared` key partitioning,
//! hex validation, value hashing, refusal precedence, and receipt matching
//! (Refs #20785).

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{ReconstructReason, TrustLedger, VerificationPosture};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value, value_result,
};
use proptest::prelude::*;

fn to_lower_hex(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn memo_value_strategy() -> impl Strategy<Value = MemoValue> {
    (
        prop::collection::vec(any::<u8>(), 0..=48),
        prop::collection::vec(any::<u8>(), 0..=48),
    )
        .prop_map(|(output, next_snapshot)| MemoValue {
            output,
            next_snapshot,
        })
}

proptest! {
    #[test]
    fn shared_key_is_deterministic_64_lower_hex_and_domain_separated(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        scope_a in "[a-z0-9._:/-]{1,20}",
        scope_b in "[a-z0-9._:/-]{1,20}",
        key_bytes in any::<[u8; 32]>(),
    ) {
        let memo_key = to_lower_hex(&key_bytes);
        let derived_1 = shared_key(&secret_a, &scope_a, &memo_key);
        let derived_2 = shared_key(&secret_a, &scope_a, &memo_key);
        prop_assert_eq!(&derived_1, &derived_2);

        if let Some(ref k) = derived_1 {
            prop_assert_eq!(k.len(), 64);
            prop_assert!(k.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
            prop_assert_ne!(k, &memo_key);
        } else {
            return Err(TestCaseError::fail("valid 64-char lower hex key returned None"));
        }

        if secret_a != secret_b {
            let derived_other_secret = shared_key(&secret_b, &scope_a, &memo_key);
            prop_assert_ne!(derived_1.as_ref(), derived_other_secret.as_ref());
        }
        if scope_a != scope_b {
            let derived_other_scope = shared_key(&secret_a, &scope_b, &memo_key);
            prop_assert_ne!(derived_1.as_ref(), derived_other_scope.as_ref());
        }
    }

    #[test]
    fn malformed_memo_keys_rejected_across_all_entry_points(
        secret in any::<[u8; 32]>(),
        builder_seed in any::<[u8; 32]>(),
        scope in "[a-z]{1,12}",
        bad_key in prop_oneof![
            "[0-9a-f]{0,63}",
            "[0-9a-f]{65,72}",
            "[0-9A-F]{64}".prop_filter("has uppercase", |s| s.bytes().any(|b| b.is_ascii_uppercase())),
            "[g-z]{64}",
        ],
        value in memo_value_strategy(),
    ) {
        let builder = SigningKey::from_bytes(&builder_seed);
        prop_assert!(shared_key(&secret, &scope, &bad_key).is_none());
        prop_assert!(value_result(&bad_key, &value).is_none());
        prop_assert!(sign_value(&builder, &bad_key, &value).is_none());

        let mut ledger = TrustLedger::default();
        let offer = SharedMemoOffer {
            value: value.clone(),
            receipts: Vec::new(),
        };
        prop_assert!(audit_offer(&mut ledger, &bad_key, &value, &offer).is_none());

        // Eligible function with bad key returns Refuse(BadKey).
        let eligible = MemoEligibility::new(true, Vec::<String>::new());
        let admission = admit_offer(
            &eligible,
            &VerificationPosture::AlwaysReconstruct,
            &ledger,
            &secret,
            &bad_key,
            &offer,
        );
        prop_assert_eq!(admission, SharedAdmission::Refuse(RefuseReason::BadKey));

        // Ineligible function with bad key returns Refuse(Ineligible) first.
        let ineligible = MemoEligibility::new(false, Vec::<String>::new());
        let inelig_admission = admit_offer(
            &ineligible,
            &VerificationPosture::AlwaysReconstruct,
            &ledger,
            &secret,
            &bad_key,
            &offer,
        );
        prop_assert_eq!(inelig_admission, SharedAdmission::Refuse(RefuseReason::Ineligible));
    }

    #[test]
    fn value_result_hashes_match_blake3_and_sign_value_binds_exact_bytes(
        key_bytes in any::<[u8; 32]>(),
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        val_a in memo_value_strategy(),
        val_b in memo_value_strategy(),
    ) {
        let memo_key = to_lower_hex(&key_bytes);
        let builder = SigningKey::from_bytes(&builder_seed);
        let res_a = value_result(&memo_key, &val_a);
        let Some(expected_a) = res_a else {
            return Err(TestCaseError::fail("value_result returned None for valid key"));
        };
        prop_assert_eq!(expected_a.memo_key, key_bytes);
        prop_assert_eq!(expected_a.output_hash, *blake3::hash(&val_a.output).as_bytes());
        prop_assert_eq!(
            expected_a.next_snapshot_hash,
            *blake3::hash(&val_a.next_snapshot).as_bytes()
        );

        let Some(receipt_a) = sign_value(&builder, &memo_key, &val_a) else {
            return Err(TestCaseError::fail("sign_value returned None for valid key"));
        };
        prop_assert_eq!(receipt_a.result, expected_a);

        // AlwaysReconstruct posture reconstructs even with a matching signed receipt.
        let eligible = MemoEligibility::new(true, Vec::<String>::new());
        let ledger = TrustLedger::default();
        let offer = SharedMemoOffer {
            value: val_b,
            receipts: vec![receipt_a],
        };
        let decision = admit_offer(
            &eligible,
            &VerificationPosture::AlwaysReconstruct,
            &ledger,
            &audit_seed,
            &memo_key,
            &offer,
        );
        prop_assert_eq!(
            decision,
            SharedAdmission::Reconstruct(ReconstructReason::PostureRequiresIt)
        );
    }
}
