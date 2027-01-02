//! Additive property-based and boundary audit tests for
//! `id_worlds::world_memo_shared` (`Run 20261230-054305`, `Refs #20785`).
//!
//! Focuses on contracts not pinned by earlier suites:
//! - Mixed honest + mismatched receipts in a single `SharedMemoOffer`:
//!   `admit_offer` filters to matching receipts and serves from the honest
//!   builder, while `audit_offer` inspects every receipt unfiltered and
//!   quarantines only the lying builder.
//! - Swapping `output` and `next_snapshot` (or mutating `next_snapshot` alone)
//!   invalidates receipts and forces reconstruction.
//! - Uppercase 64-char hex keys and 64-byte non-ASCII UTF-8 keys are rejected
//!   across all entry points, and a rejected `audit_offer` never mutates
//!   `TrustLedger`.
//! - Chained `shared_key` partitioning and strict refusal precedence
//!   (`Ineligible` > `BadKey` > `BadPosture`).

use std::collections::BTreeSet;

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

fn is_lower_hex_64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn builder_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pure_eligibility() -> MemoEligibility {
    MemoEligibility::new(true, Vec::<String>::new())
}

fn trusted_posture(builders: impl IntoIterator<Item = SigningKey>) -> VerificationPosture {
    VerificationPosture::TrustedBuilder {
        builders: builders
            .into_iter()
            .map(|key| key.verifying_key().to_bytes())
            .collect::<BTreeSet<_>>(),
        spot_check_per_mille: 0,
    }
}

fn arb_memo_value() -> impl Strategy<Value = MemoValue> {
    (
        prop::collection::vec(any::<u8>(), 0..=64),
        prop::collection::vec(any::<u8>(), 0..=64),
    )
        .prop_map(|(output, next_snapshot)| MemoValue {
            output,
            next_snapshot,
        })
}

proptest! {
    #[test]
    fn prop_mixed_honest_and_mismatched_receipts_serve_honest_while_audit_quarantines_liar(
        key_bytes in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        honest in arb_memo_value(),
        mut lie in arb_memo_value(),
        honest_seed in 1_u8..=250,
        seed_offset in 1_u8..=4,
        liar_first in any::<bool>(),
    ) {
        if lie == honest {
            lie.output.push(0xff);
        }
        let liar_seed = honest_seed.wrapping_add(seed_offset);
        prop_assume!(liar_seed != honest_seed);

        let memo_key = to_lower_hex(&key_bytes);
        let honest_key = builder_key(honest_seed);
        let liar_key = builder_key(liar_seed);

        let Some(honest_receipt) = sign_value(&honest_key, &memo_key, &honest) else {
            return Err(TestCaseError::fail("sign_value failed for valid hex key"));
        };
        let Some(liar_receipt) = sign_value(&liar_key, &memo_key, &lie) else {
            return Err(TestCaseError::fail("sign_value failed for valid hex key"));
        };

        let receipts = if liar_first {
            vec![liar_receipt.clone(), honest_receipt]
        } else {
            vec![honest_receipt, liar_receipt.clone()]
        };
        let mixed_offer = SharedMemoOffer {
            value: honest.clone(),
            receipts,
        };

        let posture = trusted_posture([honest_key.clone(), liar_key.clone()]);
        let mut ledger = TrustLedger::new();

        // admit_offer filters receipts to those matching the offered bytes.
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &ledger,
                &audit_seed,
                &memo_key,
                &mixed_offer,
            ),
            SharedAdmission::Serve {
                vouched_by: vec![honest_key.verifying_key().to_bytes()],
            }
        );

        // audit_offer inspects every receipt in the offer unfiltered, quarantining the liar.
        let Some(outcome) = audit_offer(&mut ledger, &memo_key, &honest, &mixed_offer) else {
            return Err(TestCaseError::fail("audit_offer returned None for valid hex key"));
        };
        prop_assert_eq!(outcome.quarantined.len(), 1);

        // The honest builder remains trusted and serves the honest offer.
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &ledger,
                &audit_seed,
                &memo_key,
                &mixed_offer,
            ),
            SharedAdmission::Serve {
                vouched_by: vec![honest_key.verifying_key().to_bytes()],
            }
        );

        // The quarantined liar can no longer vouch even for bytes matching its own receipt.
        let liar_only_offer = SharedMemoOffer {
            value: lie,
            receipts: vec![liar_receipt],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &ledger,
                &audit_seed,
                &memo_key,
                &liar_only_offer,
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    #[test]
    fn prop_swapped_output_and_next_snapshot_or_snapshot_only_tamper_rejected(
        key_bytes in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        output in prop::collection::vec(any::<u8>(), 0..=48),
        mut next_snapshot in prop::collection::vec(any::<u8>(), 0..=48),
        seed in 1_u8..=255,
    ) {
        if next_snapshot == output {
            next_snapshot.push(0x5a);
        }
        let memo_key = to_lower_hex(&key_bytes);
        let original = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };
        let swapped = MemoValue {
            output: next_snapshot.clone(),
            next_snapshot: output.clone(),
        };
        let mut snapshot_mutated = original.clone();
        snapshot_mutated.next_snapshot.push(0x01);

        prop_assert_ne!(
            value_result(&memo_key, &original),
            value_result(&memo_key, &swapped)
        );
        prop_assert_ne!(
            value_result(&memo_key, &original),
            value_result(&memo_key, &snapshot_mutated)
        );

        let key = builder_key(seed);
        let Some(receipt) = sign_value(&key, &memo_key, &original) else {
            return Err(TestCaseError::fail("sign_value failed for valid hex key"));
        };
        let posture = trusted_posture([key]);
        let ledger = TrustLedger::new();

        let swapped_offer = SharedMemoOffer {
            value: swapped,
            receipts: vec![receipt.clone()],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &ledger,
                &audit_seed,
                &memo_key,
                &swapped_offer,
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );

        let snapshot_offer = SharedMemoOffer {
            value: snapshot_mutated,
            receipts: vec![receipt],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &ledger,
                &audit_seed,
                &memo_key,
                &snapshot_offer,
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    #[test]
    fn prop_uppercase_hex_rejected_without_mutating_ledger(
        mut key_bytes in any::<[u8; 32]>(),
        scope_secret in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        offered in arb_memo_value(),
        mut recomputed in arb_memo_value(),
        seed in 1_u8..=255,
    ) {
        // Guarantee at least one alphabetic hex nibble so uppercasing strictly differs.
        key_bytes[0] = (key_bytes[0] & 0x0f) | 0xa0;
        if recomputed == offered {
            recomputed.next_snapshot.push(0xfe);
        }

        let lower_key = to_lower_hex(&key_bytes);
        let upper_key = lower_key.to_ascii_uppercase();
        prop_assert_ne!(&lower_key, &upper_key);

        let key = builder_key(seed);
        let Some(receipt) = sign_value(&key, &lower_key, &offered) else {
            return Err(TestCaseError::fail("sign_value failed for valid lowercase hex"));
        };
        let offer = SharedMemoOffer {
            value: offered,
            receipts: vec![receipt],
        };
        let posture = trusted_posture([key.clone()]);
        let mut ledger = TrustLedger::new();

        prop_assert!(value_result(&upper_key, &offer.value).is_none());
        prop_assert!(shared_key(&scope_secret, "scope-a", &upper_key).is_none());
        prop_assert!(sign_value(&key, &upper_key, &offer.value).is_none());
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &ledger,
                &audit_seed,
                &upper_key,
                &offer,
            ),
            SharedAdmission::Refuse(RefuseReason::BadKey)
        );

        // Bad-key audit_offer returns None and leaves the ledger untouched.
        prop_assert!(audit_offer(&mut ledger, &upper_key, &recomputed, &offer).is_none());
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &ledger,
                &audit_seed,
                &lower_key,
                &offer,
            ),
            SharedAdmission::Serve {
                vouched_by: vec![key.verifying_key().to_bytes()],
            }
        );
    }

    #[test]
    fn prop_shared_key_chained_partitioning_and_scope_secret_isolation(
        key_bytes in any::<[u8; 32]>(),
        secret_a in any::<[u8; 32]>(),
        mut secret_b in any::<[u8; 32]>(),
        scope_a in "[a-z0-9_-]{1,24}",
        mut scope_b in "[a-z0-9_-]{1,24}",
        val in arb_memo_value(),
    ) {
        if secret_b == secret_a {
            secret_b[0] ^= 0x01;
        }
        if scope_b == scope_a {
            scope_b.push('z');
        }
        let memo_key = to_lower_hex(&key_bytes);

        let Some(part_a) = shared_key(&secret_a, &scope_a, &memo_key) else {
            return Err(TestCaseError::fail("shared_key returned None for valid key"));
        };
        let Some(part_b_secret) = shared_key(&secret_b, &scope_a, &memo_key) else {
            return Err(TestCaseError::fail("shared_key returned None for valid key"));
        };
        let Some(part_b_scope) = shared_key(&secret_a, &scope_b, &memo_key) else {
            return Err(TestCaseError::fail("shared_key returned None for valid key"));
        };

        prop_assert!(is_lower_hex_64(&part_a));
        prop_assert_ne!(&part_a, &memo_key);
        prop_assert_ne!(&part_a, &part_b_secret);
        prop_assert_ne!(&part_a, &part_b_scope);
        prop_assert_eq!(shared_key(&secret_a, &scope_a, &memo_key), Some(part_a.clone()));

        // Partitioned output is itself a valid 64-char lowercase hex digest.
        prop_assert!(value_result(&part_a, &val).is_some());
        let Some(chained) = shared_key(&secret_b, &scope_b, &part_a) else {
            return Err(TestCaseError::fail("chained shared_key returned None"));
        };
        prop_assert!(is_lower_hex_64(&chained));
        prop_assert_ne!(&chained, &part_a);
    }
}

#[test]
fn sixty_four_byte_utf8_non_ascii_key_rejected_across_all_entrypoints() {
    // 32 two-byte UTF-8 characters => 64 bytes, 32 chars; must be rejected cleanly.
    let utf8_64_bytes = "é".repeat(32);
    assert_eq!(utf8_64_bytes.len(), 64);

    let val = MemoValue {
        output: b"out".to_vec(),
        next_snapshot: b"snap".to_vec(),
    };
    let key = builder_key(7);
    let offer = SharedMemoOffer {
        value: val.clone(),
        receipts: Vec::new(),
    };
    let posture = trusted_posture([key.clone()]);
    let mut ledger = TrustLedger::new();

    assert!(value_result(&utf8_64_bytes, &val).is_none());
    assert!(shared_key(&[9; 32], "tenant", &utf8_64_bytes).is_none());
    assert!(sign_value(&key, &utf8_64_bytes, &val).is_none());
    assert!(audit_offer(&mut ledger, &utf8_64_bytes, &val, &offer).is_none());
    assert_eq!(
        admit_offer(
            &pure_eligibility(),
            &posture,
            &ledger,
            &[3; 32],
            &utf8_64_bytes,
            &offer,
        ),
        SharedAdmission::Refuse(RefuseReason::BadKey)
    );
}

#[test]
fn refusal_precedence_ineligible_beats_bad_key_and_bad_key_beats_bad_posture() {
    let valid_key = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    let bad_key = "not-a-valid-hex-digest";
    let bad_posture = VerificationPosture::Quorum {
        k: 0,
        builders: BTreeSet::new(),
    };
    let offer = SharedMemoOffer {
        value: MemoValue {
            output: b"o".to_vec(),
            next_snapshot: b"s".to_vec(),
        },
        receipts: Vec::new(),
    };
    let ledger = TrustLedger::new();
    let seed = [5; 32];

    let impure = MemoEligibility::new(false, Vec::<String>::new());
    let granted = MemoEligibility::new(true, [String::from("fs")]);

    assert_eq!(
        admit_offer(&impure, &bad_posture, &ledger, &seed, bad_key, &offer),
        SharedAdmission::Refuse(RefuseReason::Ineligible)
    );
    assert_eq!(
        admit_offer(&granted, &bad_posture, &ledger, &seed, bad_key, &offer),
        SharedAdmission::Refuse(RefuseReason::Ineligible)
    );
    assert_eq!(
        admit_offer(
            &pure_eligibility(),
            &bad_posture,
            &ledger,
            &seed,
            bad_key,
            &offer,
        ),
        SharedAdmission::Refuse(RefuseReason::BadKey)
    );
    assert_eq!(
        admit_offer(
            &pure_eligibility(),
            &bad_posture,
            &ledger,
            &seed,
            valid_key,
            &offer,
        ),
        SharedAdmission::Refuse(RefuseReason::BadPosture)
    );
}

// ABI.md drift audit (2027-01-02T17:23:35Z, base 77be6704dde8, model Gemini):
// Pure-Rust proptest suite for id_worlds::world_memo_shared (admit_offer, audit_offer, shared_key, sign_value, TrustLedger, SharedMemoOffer). Zero C/Roc FFI or ABI symbols; no ABI.md drift.
// Verified statically (compiled_by_producer: false); Refs #20792, Refs #20785.
