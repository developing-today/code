//! Property-based invariants for `id_worlds::world_memo_shared` (Refs #20785).

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{TrustLedger, VerificationPosture};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value, value_result,
};
use proptest::prelude::*;

fn hex64_from_bytes(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn memo_value_strat() -> impl Strategy<Value = MemoValue> {
    (
        prop::collection::vec(any::<u8>(), 0..64),
        prop::collection::vec(any::<u8>(), 0..64),
    )
        .prop_map(|(output, next_snapshot)| MemoValue {
            output,
            next_snapshot,
        })
}

proptest! {
    #[test]
    fn value_result_matches_blake3_hashes_and_rejects_bad_keys(
        key_bytes in any::<[u8; 32]>(),
        value in memo_value_strat(),
    ) {
        let valid = hex64_from_bytes(&key_bytes);
        let Some(res) = value_result(&valid, &value) else {
            return Err(TestCaseError::fail("value_result returned None for valid key"));
        };
        prop_assert_eq!(res.memo_key, key_bytes);
        prop_assert_eq!(res.output_hash, *blake3::hash(&value.output).as_bytes());
        prop_assert_eq!(res.next_snapshot_hash, *blake3::hash(&value.next_snapshot).as_bytes());

        // Uppercase hex and wrong lengths must be rejected.
        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert!(value_result(&upper, &value).is_none());
        }
        prop_assert!(value_result(&valid[..63], &value).is_none());
        let too_long = format!("{valid}0");
        prop_assert!(value_result(&too_long, &value).is_none());
    }

    #[test]
    fn shared_key_is_deterministic_lowercase_hex64_and_rejects_bad_keys(
        secret in any::<[u8; 32]>(),
        scope in "[a-z0-9_-]{0,16}",
        key_bytes in any::<[u8; 32]>(),
    ) {
        let valid = hex64_from_bytes(&key_bytes);
        let Some(first) = shared_key(&secret, &scope, &valid) else {
            return Err(TestCaseError::fail("shared_key returned None for valid key"));
        };
        let Some(second) = shared_key(&secret, &scope, &valid) else {
            return Err(TestCaseError::fail("shared_key returned None for valid key"));
        };
        prop_assert_eq!(&first, &second);
        prop_assert_eq!(first.len(), 64);
        prop_assert!(first.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert!(shared_key(&secret, &scope, "not-a-hex-digest").is_none());
    }

    #[test]
    fn ineligible_calls_are_always_refused_before_key_parsing(
        certified_pure in any::<bool>(),
        grant in "[a-z*]{1,8}",
        bad_key in ".*",
        audit_seed in any::<[u8; 32]>(),
        value in memo_value_strat(),
    ) {
        prop_assume!(!certified_pure || !grant.is_empty());
        let eligibility = if certified_pure {
            MemoEligibility::new(true, [grant])
        } else {
            MemoEligibility::new(false, Vec::new())
        };
        let offer = SharedMemoOffer {
            value,
            receipts: Vec::new(),
        };
        let admission = admit_offer(
            &eligibility,
            &VerificationPosture::AlwaysReconstruct,
            &TrustLedger::default(),
            &audit_seed,
            &bad_key,
            &offer,
        );
        prop_assert_eq!(admission, SharedAdmission::Refuse(RefuseReason::Ineligible));
    }

    #[test]
    fn eligible_bad_key_refused_and_sign_audit_round_trip(
        builder_seed in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        value in memo_value_strat(),
    ) {
        let eligibility = MemoEligibility::new(true, Vec::new());
        let offer_empty = SharedMemoOffer {
            value: value.clone(),
            receipts: Vec::new(),
        };
        let bad = admit_offer(
            &eligibility,
            &VerificationPosture::AlwaysReconstruct,
            &TrustLedger::default(),
            &audit_seed,
            "zzzz",
            &offer_empty,
        );
        prop_assert_eq!(bad, SharedAdmission::Refuse(RefuseReason::BadKey));

        let valid = hex64_from_bytes(&key_bytes);
        let signing_key = SigningKey::from_bytes(&builder_seed);
        let Some(receipt) = sign_value(&signing_key, &valid, &value) else {
            return Err(TestCaseError::fail("sign_value returned None for valid key"));
        };
        let offer = SharedMemoOffer {
            value: value.clone(),
            receipts: vec![receipt],
        };
        let mut ledger = TrustLedger::default();
        let outcome = audit_offer(&mut ledger, &valid, &value, &offer);
        prop_assert!(outcome.is_some());
        prop_assert!(audit_offer(&mut ledger, "bad", &value, &offer).is_none());
    }
}
