//! Property-based tests for shared pure-call memo admission (`world_memo_shared`)
//! and volatile runtime memo identity/slots/sets (`runtime_memo`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{ReconstructReason, TrustLedger, VerificationPosture};
use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value, value_result,
};
use proptest::prelude::*;

fn to_hex_32(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 0x0f)]));
    }
    out
}

fn arb_memo_value() -> impl Strategy<Value = MemoValue> {
    (
        prop::collection::vec(any::<u8>(), 0..96),
        prop::collection::vec(any::<u8>(), 0..96),
    )
        .prop_map(|(output, next_snapshot)| MemoValue {
            output,
            next_snapshot,
        })
}

fn arb_runtime_input() -> impl Strategy<Value = RuntimeMemoInput> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
    )
        .prop_map(
            |(visibility_scope, program, runtime_profile, state, input)| RuntimeMemoInput {
                visibility_scope,
                program,
                runtime_profile,
                state,
                input,
            },
        )
}

fn arb_valid_entrypoint() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_.:/-]{1,64}"
}

fn trusted_posture(builder_key: &SigningKey) -> VerificationPosture {
    VerificationPosture::TrustedBuilder {
        builders: BTreeSet::from([builder_key.verifying_key().to_bytes()]),
        spot_check_per_mille: 0,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_shared_key_domain_partitioning_and_malformed_key_rejection(
        key_bytes in any::<[u8; 32]>(),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        scope_a in "[a-z0-9_-]{1,24}",
        scope_b in "[a-z0-9_-]{1,24}",
        val in arb_memo_value(),
    ) {
        let hex_key = to_hex_32(&key_bytes);
        let sk_a = shared_key(&secret_a, &scope_a, &hex_key);
        let sk_a_again = shared_key(&secret_a, &scope_a, &hex_key);
        prop_assert_eq!(sk_a.as_deref(), sk_a_again.as_deref());

        let Some(sk_a_str) = sk_a else {
            return Err(TestCaseError::fail("valid 64-char hex key must partition"));
        };
        prop_assert_eq!(sk_a_str.len(), 64);
        prop_assert!(sk_a_str.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_ne!(sk_a_str.as_str(), hex_key.as_str());

        if scope_a != scope_b {
            let sk_b = shared_key(&secret_a, &scope_b, &hex_key);
            prop_assert_ne!(sk_b.as_deref(), Some(sk_a_str.as_str()));
        }
        if secret_a != secret_b {
            let sk_other_secret = shared_key(&secret_b, &scope_a, &hex_key);
            prop_assert_ne!(sk_other_secret.as_deref(), Some(sk_a_str.as_str()));
        }

        // Malformed keys: truncated, uppercase, and non-hex must all be rejected cleanly.
        let truncated = &hex_key[..63];
        let upper = hex_key.to_ascii_uppercase();
        let non_hex = format!("z{}", &hex_key[1..]);
        for bad in [truncated, non_hex.as_str()] {
            prop_assert!(shared_key(&secret_a, &scope_a, bad).is_none());
            prop_assert!(value_result(bad, &val).is_none());
        }
        if upper != hex_key {
            prop_assert!(shared_key(&secret_a, &scope_a, &upper).is_none());
            prop_assert!(value_result(&upper, &val).is_none());
        }
    }

    #[test]
    fn prop_admit_offer_eligibility_tamper_and_bad_posture_invariants(
        key_bytes in any::<[u8; 32]>(),
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        val in arb_memo_value(),
        tamper_byte in any::<u8>(),
        grant_name in "[a-z]{1,12}",
    ) {
        let hex_key = to_hex_32(&key_bytes);
        let builder = SigningKey::from_bytes(&builder_seed);
        let posture = trusted_posture(&builder);
        let ledger = TrustLedger::new();
        let pure = MemoEligibility::new(true, Vec::<String>::new());

        let Some(receipt) = sign_value(&builder, &hex_key, &val) else {
            return Err(TestCaseError::fail("sign_value must succeed for valid hex key"));
        };
        let offer = SharedMemoOffer {
            value: val.clone(),
            receipts: vec![receipt.clone()],
        };

        // 1. Valid signed offer for an eligible function is served.
        prop_assert_eq!(
            admit_offer(&pure, &posture, &ledger, &audit_seed, &hex_key, &offer),
            SharedAdmission::Serve {
                vouched_by: vec![builder.verifying_key().to_bytes()],
            }
        );

        // 2. Ineligible functions (not pure OR non-empty grants) are refused before key/posture checks.
        let impure = MemoEligibility::new(false, Vec::<String>::new());
        let granted = MemoEligibility::new(true, [grant_name]);
        prop_assert_eq!(
            admit_offer(&impure, &posture, &ledger, &audit_seed, "not-a-key", &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );
        prop_assert_eq!(
            admit_offer(&granted, &posture, &ledger, &audit_seed, &hex_key, &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );

        // 3. Bad key for eligible function returns Refuse(BadKey).
        prop_assert_eq!(
            admit_offer(&pure, &posture, &ledger, &audit_seed, "short", &offer),
            SharedAdmission::Refuse(RefuseReason::BadKey)
        );

        // 4. Malformed posture returns Refuse(BadPosture).
        let bad_posture = VerificationPosture::Quorum {
            k: 0,
            builders: BTreeSet::new(),
        };
        prop_assert_eq!(
            admit_offer(&pure, &bad_posture, &ledger, &audit_seed, &hex_key, &offer),
            SharedAdmission::Refuse(RefuseReason::BadPosture)
        );

        // 5. Swapping output bytes invalidates the receipt match and forces Reconstruct.
        let mut tampered_val = val;
        tampered_val.output.push(tamper_byte);
        let tampered_offer = SharedMemoOffer {
            value: tampered_val,
            receipts: vec![receipt],
        };
        prop_assert_eq!(
            admit_offer(&pure, &posture, &ledger, &audit_seed, &hex_key, &tampered_offer),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    #[test]
    fn prop_audit_offer_quarantines_lying_builder_only(
        key_bytes in any::<[u8; 32]>(),
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        truth in arb_memo_value(),
        extra_byte in any::<u8>(),
    ) {
        let hex_key = to_hex_32(&key_bytes);
        let builder = SigningKey::from_bytes(&builder_seed);
        let posture = trusted_posture(&builder);
        let pure = MemoEligibility::new(true, Vec::<String>::new());

        // Honest case: audit quarantines nobody and builder remains trusted.
        let Some(honest_receipt) = sign_value(&builder, &hex_key, &truth) else {
            return Err(TestCaseError::fail("honest sign_value must succeed"));
        };
        let honest_offer = SharedMemoOffer {
            value: truth.clone(),
            receipts: vec![honest_receipt],
        };
        let mut honest_ledger = TrustLedger::new();
        let Some(honest_outcome) = audit_offer(&mut honest_ledger, &hex_key, &truth, &honest_offer) else {
            return Err(TestCaseError::fail("audit_offer must return Some for valid key"));
        };
        prop_assert!(honest_outcome.quarantined.is_empty());
        prop_assert_eq!(
            admit_offer(&pure, &posture, &honest_ledger, &audit_seed, &hex_key, &honest_offer),
            SharedAdmission::Serve {
                vouched_by: vec![builder.verifying_key().to_bytes()],
            }
        );

        // Lying case: builder signs a value that differs from recomputed truth.
        let mut lie = truth.clone();
        lie.next_snapshot.push(extra_byte);
        let Some(lie_receipt) = sign_value(&builder, &hex_key, &lie) else {
            return Err(TestCaseError::fail("lie sign_value must succeed"));
        };
        let lie_offer = SharedMemoOffer {
            value: lie,
            receipts: vec![lie_receipt],
        };
        let mut lie_ledger = TrustLedger::new();
        let Some(lie_outcome) = audit_offer(&mut lie_ledger, &hex_key, &truth, &lie_offer) else {
            return Err(TestCaseError::fail("audit_offer must return Some for valid key"));
        };
        prop_assert_eq!(lie_outcome.quarantined.len(), 1);
        prop_assert_eq!(
            admit_offer(&pure, &posture, &lie_ledger, &audit_seed, &hex_key, &lie_offer),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    #[test]
    fn prop_runtime_memo_key_sensitivity_and_entrypoint_validation(
        input in arb_runtime_input(),
        ep_a in arb_valid_entrypoint(),
        ep_b in arb_valid_entrypoint(),
        flip_mask in 1_u8..=255_u8,
    ) {
        let key_a = RuntimeMemoKey::derive(input, &ep_a);
        let key_a2 = RuntimeMemoKey::derive(input, &ep_a);
        prop_assert_eq!(key_a, key_a2);

        let Ok(k_a) = key_a else {
            return Err(TestCaseError::fail("valid ASCII entrypoint must derive"));
        };
        if ep_a != ep_b {
            let Ok(k_b) = RuntimeMemoKey::derive(input, &ep_b) else {
                return Err(TestCaseError::fail("second valid entrypoint must derive"));
            };
            prop_assert_ne!(k_a.bytes(), k_b.bytes());
        }

        // Mutating any single digest field must change the derived key.
        let mut diff_scope = input;
        diff_scope.visibility_scope[0] ^= flip_mask;
        let mut diff_prog = input;
        diff_prog.program[0] ^= flip_mask;
        let mut diff_prof = input;
        diff_prof.runtime_profile[0] ^= flip_mask;
        let mut diff_state = input;
        diff_state.state[0] ^= flip_mask;
        let mut diff_in = input;
        diff_in.input[0] ^= flip_mask;

        for mutated in [diff_scope, diff_prog, diff_prof, diff_state, diff_in] {
            let Ok(k_mut) = RuntimeMemoKey::derive(mutated, &ep_a) else {
                return Err(TestCaseError::fail("mutated input with valid entrypoint must derive"));
            };
            prop_assert_ne!(k_a.bytes(), k_mut.bytes());
        }

        // Invalid entrypoints: empty, >64 bytes, or containing whitespace/disallowed punctuation.
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        let too_long = "a".repeat(65);
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, &too_long),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, "bad entry"),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
    }

    #[test]
    fn prop_runtime_memo_record_and_slot_invariants(
        input in arb_runtime_input(),
        ep in arb_valid_entrypoint(),
        fuel_spent in 1_u64..100_000_u64,
        payload in prop::collection::vec(any::<u8>(), 0..64),
        extra in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let Ok(key) = RuntimeMemoKey::derive(input, &ep) else {
            return Err(TestCaseError::fail("valid entrypoint must derive"));
        };
        let record = RuntimeMemoRecord::from_execution(key, fuel_spent, &payload);
        prop_assert_eq!(record.verify(key, fuel_spent, &payload), Ok(()));
        prop_assert_eq!(
            record.verify(key, fuel_spent - 1, &payload),
            Err(RuntimeMemoError::FuelCeiling)
        );

        let mut wrong_payload = payload.clone();
        wrong_payload.extend_from_slice(&extra);
        prop_assert_eq!(
            record.verify(key, fuel_spent, &wrong_payload),
            Err(RuntimeMemoError::ResultMismatch)
        );

        let mut other_input = input;
        other_input.input[0] ^= 0xff;
        let Ok(other_key) = RuntimeMemoKey::derive(other_input, &ep) else {
            return Err(TestCaseError::fail("other_input must derive"));
        };
        prop_assert_eq!(
            record.verify(other_key, fuel_spent, &payload),
            Err(RuntimeMemoError::WrongCall)
        );

        // Slot tests: scope isolation, payload limit without clobbering, fuel ceiling, and clear.
        let mut slot = RuntimeMemoSlot::new(input.visibility_scope, payload.len());
        prop_assert_eq!(slot.store_execution(input, &ep, fuel_spent, &payload), Ok(()));
        prop_assert_eq!(slot.lookup(input, &ep, fuel_spent), Ok(Some(payload.as_slice())));
        prop_assert_eq!(
            slot.lookup(input, &ep, fuel_spent - 1),
            Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling))
        );
        prop_assert_eq!(slot.lookup(other_input, &ep, fuel_spent), Ok(None));

        // Oversized store is rejected and preserves the existing entry.
        prop_assert_eq!(
            slot.store_execution(other_input, &ep, fuel_spent, &wrong_payload),
            Err(RuntimeMemoSlotError::ResultTooLarge)
        );
        prop_assert_eq!(slot.lookup(input, &ep, fuel_spent), Ok(Some(payload.as_slice())));

        // Wrong scope is rejected on both store and lookup.
        let mut wrong_scope_input = input;
        wrong_scope_input.visibility_scope[0] ^= 0x01;
        prop_assert_eq!(
            slot.store_execution(wrong_scope_input, &ep, fuel_spent, &payload),
            Err(RuntimeMemoSlotError::WrongScope)
        );
        prop_assert_eq!(
            slot.lookup(wrong_scope_input, &ep, fuel_spent),
            Err(RuntimeMemoSlotError::WrongScope)
        );

        slot.clear();
        prop_assert_eq!(slot.lookup(input, &ep, fuel_spent), Ok(None));
    }

    #[test]
    fn prop_runtime_memo_set_budget_replacement_and_removal(
        base in arb_runtime_input(),
        ep in arb_valid_entrypoint(),
        fuel in 0_u64..10_000_u64,
        p1 in prop::collection::vec(any::<u8>(), 1..32),
        p2 in prop::collection::vec(any::<u8>(), 1..32),
        p3 in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut in2 = base;
        in2.input[0] ^= 0x01;
        let mut in3 = base;
        in3.input[0] ^= 0x02;

        // Budget admits exactly p1 + p2 bytes and at most 2 entries.
        let byte_budget = p1.len() + p2.len();
        let mut set = RuntimeMemoSet::new(base.visibility_scope, 2, byte_budget);
        prop_assert_eq!(set.store_execution(base, &ep, fuel, &p1), Ok(()));
        prop_assert_eq!(set.store_execution(in2, &ep, fuel, &p2), Ok(()));

        // Third distinct call hits EntryLimit without evicting existing entries.
        prop_assert_eq!(
            set.store_execution(in3, &ep, fuel, &[]),
            Err(RuntimeMemoSetError::EntryLimit)
        );
        prop_assert_eq!(set.lookup(base, &ep, fuel), Ok(Some(p1.as_slice())));
        prop_assert_eq!(set.lookup(in2, &ep, fuel), Ok(Some(p2.as_slice())));

        // Replacing an existing entry within byte budget succeeds even at max_entries.
        let replacement = &p1[..p1.len().min(p3.len())];
        prop_assert_eq!(set.store_execution(base, &ep, fuel, replacement), Ok(()));
        prop_assert_eq!(set.lookup(base, &ep, fuel), Ok(Some(replacement)));

        // Replacing with an over-budget payload fails with ByteLimit and preserves previous bytes.
        let too_big = vec![0xab_u8; byte_budget + 1];
        prop_assert_eq!(
            set.store_execution(base, &ep, fuel, &too_big),
            Err(RuntimeMemoSetError::ByteLimit)
        );
        prop_assert_eq!(set.lookup(base, &ep, fuel), Ok(Some(replacement)));

        // Removing frees both the slot and its byte budget; second remove returns Ok(false).
        prop_assert_eq!(set.remove(base, &ep), Ok(true));
        prop_assert_eq!(set.remove(base, &ep), Ok(false));
        prop_assert_eq!(set.lookup(base, &ep, fuel), Ok(None));

        // Now in3 fits in the freed slot with up to p1.len() bytes.
        prop_assert_eq!(set.store_execution(in3, &ep, fuel, &p1), Ok(()));
        prop_assert_eq!(set.lookup(in3, &ep, fuel), Ok(Some(p1.as_slice())));
    }
}
