//! Audit and property-based tests for `id_worlds::world_memo_shared` (Refs #20785).
//!
//! Covers conflicting-receipt filtering in `admit_offer` vs `audit_offer`,
//! `spot_check_per_mille` boundary enforcement, quarantined-builder exclusion
//! under `Quorum` with idempotent auditing, strict lowercase 64-byte hex key
//! parsing (rejecting uppercase, `0x`-prefixed, padded, and multi-byte UTF-8
//! keys), empty-scope `shared_key` partitioning, and `next_snapshot` tamper
//! sensitivity.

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

fn builder_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pure_eligibility() -> MemoEligibility {
    MemoEligibility::new(true, Vec::<String>::new())
}

fn arb_memo_value() -> impl Strategy<Value = MemoValue> {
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Pins current `admit_offer` filtering behavior when an offer carries both
    /// an honest receipt from trusted builder A and a conflicting receipt from
    /// trusted builder B: `admit_offer` filters to `receipt.result == actual`
    /// before calling `decide()`, so it still serves via A, while `audit_offer`
    /// inspects all unfiltered receipts and quarantines only B.
    #[test]
    fn prop_conflicting_receipt_filtered_in_admit_but_quarantined_in_audit(
        key_bytes in any::<[u8; 32]>(),
        honest in arb_memo_value(),
        audit_seed in any::<[u8; 32]>(),
        seed_a in 1_u8..120_u8,
        seed_b in 121_u8..240_u8,
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let mut conflicting = honest.clone();
        conflicting.output.push(0xA5);

        let key_a = builder_key(seed_a);
        let key_b = builder_key(seed_b);
        let receipt_a = sign_value(&key_a, &key_hex, &honest)
            .ok_or_else(|| TestCaseError::fail("sign_value failed for honest value"))?;
        let receipt_b = sign_value(&key_b, &key_hex, &conflicting)
            .ok_or_else(|| TestCaseError::fail("sign_value failed for conflicting value"))?;

        let offer = SharedMemoOffer {
            value: honest.clone(),
            receipts: vec![receipt_a, receipt_b],
        };
        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([
                key_a.verifying_key().to_bytes(),
                key_b.verifying_key().to_bytes(),
            ]),
            spot_check_per_mille: 0,
        };

        let mut ledger = TrustLedger::new();
        let decision = admit_offer(
            &pure_eligibility(),
            &posture,
            &ledger,
            &audit_seed,
            &key_hex,
            &offer,
        );
        prop_assert_eq!(
            decision,
            SharedAdmission::Serve {
                vouched_by: vec![key_a.verifying_key().to_bytes()],
            }
        );

        // Auditing the same offer against the honest recomputation catches B only.
        let outcome = audit_offer(&mut ledger, &key_hex, &honest, &offer)
            .ok_or_else(|| TestCaseError::fail("audit_offer returned None on valid key"))?;
        prop_assert_eq!(outcome.quarantined.len(), 1);
        prop_assert!(outcome.quarantined.iter().any(|proof| proof.receipt.builder == key_b.verifying_key().to_bytes()));
        prop_assert!(!outcome.quarantined.iter().any(|proof| proof.receipt.builder == key_a.verifying_key().to_bytes()));
    }

    /// `spot_check_per_mille` boundaries: 0 always serves an honest trusted
    /// offer, 1000 always reconstructs with `SpotCheck`, and >1000 refuses with
    /// `BadPosture`.
    #[test]
    fn prop_spot_check_boundaries_0_1000_and_overflow(
        key_bytes in any::<[u8; 32]>(),
        val in arb_memo_value(),
        audit_seed in any::<[u8; 32]>(),
        bad_rate in 1001_u16..=u16::MAX,
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let builder = builder_key(7);
        let receipt = sign_value(&builder, &key_hex, &val)
            .ok_or_else(|| TestCaseError::fail("sign_value returned None"))?;
        let offer = SharedMemoOffer {
            value: val,
            receipts: vec![receipt],
        };
        let builders = BTreeSet::from([builder.verifying_key().to_bytes()]);
        let ledger = TrustLedger::new();

        let p_zero = VerificationPosture::TrustedBuilder {
            builders: builders.clone(),
            spot_check_per_mille: 0,
        };
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &p_zero, &ledger, &audit_seed, &key_hex, &offer),
            SharedAdmission::Serve {
                vouched_by: vec![builder.verifying_key().to_bytes()],
            }
        );

        let p_full = VerificationPosture::TrustedBuilder {
            builders: builders.clone(),
            spot_check_per_mille: 1000,
        };
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &p_full, &ledger, &audit_seed, &key_hex, &offer),
            SharedAdmission::Reconstruct(ReconstructReason::SpotCheck)
        );

        let p_bad = VerificationPosture::TrustedBuilder {
            builders,
            spot_check_per_mille: bad_rate,
        };
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &p_bad, &ledger, &audit_seed, &key_hex, &offer),
            SharedAdmission::Refuse(RefuseReason::BadPosture)
        );
    }

    /// Under a 2-of-3 `Quorum` posture, once builder C is quarantined by
    /// `audit_offer`, `{A, C}` no longer meets quorum (`NoQuorum`) while
    /// `{A, B}` still serves, and repeating `audit_offer` is idempotent.
    #[test]
    fn prop_quarantined_builder_excluded_from_quorum_and_re_audit_stable(
        key_bytes in any::<[u8; 32]>(),
        truth in arb_memo_value(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let mut lie = truth.clone();
        lie.next_snapshot.push(0x5A);

        let a = builder_key(1);
        let b = builder_key(2);
        let c = builder_key(3);

        let posture = VerificationPosture::Quorum {
            k: 2,
            builders: BTreeSet::from([
                a.verifying_key().to_bytes(),
                b.verifying_key().to_bytes(),
                c.verifying_key().to_bytes(),
            ]),
        };

        let mut ledger = TrustLedger::new();
        let lying_offer = SharedMemoOffer {
            value: lie.clone(),
            receipts: vec![
                sign_value(&c, &key_hex, &lie)
                    .ok_or_else(|| TestCaseError::fail("sign_value failed for c"))?,
            ],
        };
        let first_audit = audit_offer(&mut ledger, &key_hex, &truth, &lying_offer)
            .ok_or_else(|| TestCaseError::fail("first audit_offer returned None"))?;
        prop_assert_eq!(first_audit.quarantined.len(), 1);

        // Second audit of the same lying offer preserves ledger invariants.
        let _second_audit = audit_offer(&mut ledger, &key_hex, &truth, &lying_offer)
            .ok_or_else(|| TestCaseError::fail("second audit_offer returned None"))?;

        let r_a = sign_value(&a, &key_hex, &truth)
            .ok_or_else(|| TestCaseError::fail("sign_value failed for a"))?;
        let r_b = sign_value(&b, &key_hex, &truth)
            .ok_or_else(|| TestCaseError::fail("sign_value failed for b"))?;
        let r_c = sign_value(&c, &key_hex, &truth)
            .ok_or_else(|| TestCaseError::fail("sign_value failed for c"))?;

        // {A, C} fails quorum because C is quarantined.
        let offer_ac = SharedMemoOffer {
            value: truth.clone(),
            receipts: vec![r_a.clone(), r_c],
        };
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &posture, &ledger, &audit_seed, &key_hex, &offer_ac),
            SharedAdmission::Reconstruct(ReconstructReason::NoQuorum)
        );

        // {A, B} still satisfies 2-of-3 quorum.
        let offer_ab = SharedMemoOffer {
            value: truth,
            receipts: vec![r_a, r_b],
        };
        let res_ab = admit_offer(
            &pure_eligibility(),
            &posture,
            &ledger,
            &audit_seed,
            &key_hex,
            &offer_ab,
        );
        let serve_two = matches!(res_ab, SharedAdmission::Serve { ref vouched_by } if vouched_by.len() == 2);
        prop_assert!(serve_two);
    }

    /// Mutating `next_snapshot` while leaving `output` untouched invalidates
    /// receipt matching in `admit_offer` and quarantines the signer on
    /// `audit_offer`.
    #[test]
    fn prop_next_snapshot_tamper_breaks_admission_and_triggers_quarantine(
        key_bytes in any::<[u8; 32]>(),
        val in arb_memo_value(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let builder = builder_key(42);
        let receipt = sign_value(&builder, &key_hex, &val)
            .ok_or_else(|| TestCaseError::fail("sign_value failed"))?;

        let mut tampered = val.clone();
        tampered.next_snapshot.push(0x01);

        let r_orig = value_result(&key_hex, &val)
            .ok_or_else(|| TestCaseError::fail("value_result orig None"))?;
        let r_tamp = value_result(&key_hex, &tampered)
            .ok_or_else(|| TestCaseError::fail("value_result tamp None"))?;
        prop_assert_eq!(r_orig.output_hash, r_tamp.output_hash);
        prop_assert_ne!(r_orig.next_snapshot_hash, r_tamp.next_snapshot_hash);

        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([builder.verifying_key().to_bytes()]),
            spot_check_per_mille: 0,
        };
        let mut ledger = TrustLedger::new();
        let offer = SharedMemoOffer {
            value: tampered.clone(),
            receipts: vec![receipt],
        };
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &posture, &ledger, &audit_seed, &key_hex, &offer),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );

        let outcome = audit_offer(&mut ledger, &key_hex, &tampered, &offer)
            .ok_or_else(|| TestCaseError::fail("audit_offer returned None"))?;
        prop_assert_eq!(outcome.quarantined.len(), 1);
    }

    /// Strict lowercase 64-byte hex key validation rejects uppercase hex,
    /// `0x`-prefixed hex, whitespace-padded hex, and 64-char multi-byte UTF-8
    /// strings across all public entrypoints.
    #[test]
    fn prop_strict_key_parsing_rejects_uppercase_prefix_padding_and_utf8(
        key_bytes in any::<[u8; 32]>(),
        val in arb_memo_value(),
        secret in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let lower = to_lower_hex(&key_bytes);
        let upper = lower.to_ascii_uppercase();
        let prefixed = format!("0x{lower}");
        let padded = format!(" {lower}");
        let utf8_64_chars: String = std::iter::repeat_n('é', 64).collect();

        let mut bad_keys = vec![prefixed, padded, utf8_64_chars];
        if upper != lower {
            bad_keys.push(upper);
        }

        let builder = builder_key(9);
        let offer = SharedMemoOffer {
            value: val.clone(),
            receipts: Vec::new(),
        };
        let mut ledger = TrustLedger::new();

        for bad in bad_keys {
            prop_assert!(value_result(&bad, &val).is_none());
            prop_assert!(shared_key(&secret, "scope", &bad).is_none());
            prop_assert!(sign_value(&builder, &bad, &val).is_none());
            prop_assert!(audit_offer(&mut ledger, &bad, &val, &offer).is_none());
            prop_assert_eq!(
                admit_offer(
                    &pure_eligibility(),
                    &VerificationPosture::AlwaysReconstruct,
                    &ledger,
                    &audit_seed,
                    &bad,
                    &offer,
                ),
                SharedAdmission::Refuse(RefuseReason::BadKey)
            );
        }
    }

    /// `shared_key` with empty scope `""` still yields a valid 64-char
    /// lowercase hex digest distinct from raw `memo_key`, non-empty scopes, and
    /// 1-bit flipped secrets.
    #[test]
    fn prop_shared_key_empty_scope_and_secret_bit_sensitivity(
        key_bytes in any::<[u8; 32]>(),
        secret in any::<[u8; 32]>(),
        scope in "[a-z0-9_-]{1,16}",
        bit_idx in 0_usize..256_usize,
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let empty_scoped = shared_key(&secret, "", &key_hex)
            .ok_or_else(|| TestCaseError::fail("shared_key failed for empty scope"))?;
        let non_empty_scoped = shared_key(&secret, &scope, &key_hex)
            .ok_or_else(|| TestCaseError::fail("shared_key failed for non-empty scope"))?;

        prop_assert_eq!(empty_scoped.len(), 64);
        prop_assert!(empty_scoped.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_ne!(&empty_scoped, &key_hex);
        prop_assert_ne!(&empty_scoped, &non_empty_scoped);

        let mut flipped_secret = secret;
        flipped_secret[bit_idx / 8] ^= 1_u8 << (bit_idx % 8);
        let flipped_out = shared_key(&flipped_secret, "", &key_hex)
            .ok_or_else(|| TestCaseError::fail("shared_key failed for flipped secret"))?;
        prop_assert_ne!(empty_scoped, flipped_out);
    }
}
