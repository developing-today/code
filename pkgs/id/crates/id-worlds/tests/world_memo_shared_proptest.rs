#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_worlds::world_memo_shared`.
//!
//! Exercises strict lowercase-hex memo key parsing, scope-secret key
//! partitioning, eligibility precedence, `VerificationPosture` admission
//! semantics (`AlwaysReconstruct`, `TrustedBuilder`, `Quorum`, invalid
//! postures), byte-swap rejection, and `audit_offer` quarantine monotonicity.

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
        prop::collection::vec(any::<u8>(), 0..=64),
        prop::collection::vec(any::<u8>(), 0..=64),
    )
        .prop_map(|(output, next_snapshot)| MemoValue {
            output,
            next_snapshot,
        })
}

fn arb_bad_key() -> impl Strategy<Value = String> {
    prop_oneof![
        // Wrong length lowercase hex
        prop::collection::vec(any::<u8>(), 0..=31).prop_map(|b| {
            let mut s = String::with_capacity(b.len() * 2);
            for byte in b {
                s.push_str(&format!("{byte:02x}"));
            }
            s
        }),
        // Uppercase 64-char hex (must be rejected; lowercase only)
        any::<[u8; 32]>().prop_map(|b| {
            let mut s = to_lower_hex(&b).to_ascii_uppercase();
            if !s.bytes().any(|c| c.is_ascii_uppercase()) {
                s.replace_range(0..1, "A");
            }
            s
        }),
        // 64-char string with non-hex character
        (any::<[u8; 32]>(), 0usize..64usize).prop_map(|(b, idx)| {
            let mut bytes = to_lower_hex(&b).into_bytes();
            bytes[idx] = b'g';
            String::from_utf8(bytes).unwrap()
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_lower_hex_key_hashes_match_blake3_and_bad_keys_return_none(
        key_bytes in any::<[u8; 32]>(),
        bad_key in arb_bad_key(),
        value in arb_memo_value(),
        secret in any::<[u8; 32]>(),
        scope in "[a-z0-9_-]{1,24}",
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let result = value_result(&key_hex, &value).unwrap();
        prop_assert_eq!(result.memo_key, key_bytes);
        prop_assert_eq!(result.output_hash, *blake3::hash(&value.output).as_bytes());
        prop_assert_eq!(
            result.next_snapshot_hash,
            *blake3::hash(&value.next_snapshot).as_bytes()
        );

        prop_assert!(value_result(&bad_key, &value).is_none());
        prop_assert!(shared_key(&secret, &scope, &bad_key).is_none());
        prop_assert!(sign_value(&builder_key(1), &bad_key, &value).is_none());

        let mut ledger = TrustLedger::new();
        let offer = SharedMemoOffer {
            value: value.clone(),
            receipts: Vec::new(),
        };
        prop_assert!(audit_offer(&mut ledger, &bad_key, &value, &offer).is_none());
    }

    #[test]
    fn shared_key_partitions_by_secret_scope_and_memo_key(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        scope_a in "[a-z0-9_-]{1,20}",
        scope_b in "[a-z0-9_-]{1,20}",
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        let hex_a = to_lower_hex(&key_a);
        let hex_b = to_lower_hex(&key_b);
        let part_a = shared_key(&secret_a, &scope_a, &hex_a).unwrap();
        prop_assert_eq!(part_a.len(), 64);
        prop_assert!(part_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        // Deterministic
        prop_assert_eq!(&part_a, &shared_key(&secret_a, &scope_a, &hex_a).unwrap());
        // Partitioned key does not expose raw key
        prop_assert_ne!(&part_a, &hex_a);

        if scope_a != scope_b {
            prop_assert_ne!(&part_a, &shared_key(&secret_a, &scope_b, &hex_a).unwrap());
        }
        if secret_a != secret_b {
            prop_assert_ne!(&part_a, &shared_key(&secret_b, &scope_a, &hex_a).unwrap());
        }
        if key_a != key_b {
            prop_assert_ne!(&part_a, &shared_key(&secret_a, &scope_a, &hex_b).unwrap());
        }
    }

    #[test]
    fn eligibility_precedes_key_and_posture_validation(
        bad_key in arb_bad_key(),
        grant in "[a-z]{2,12}",
        certified_pure in any::<bool>(),
        value in arb_memo_value(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let grants = if certified_pure {
            vec![grant]
        } else {
            Vec::new()
        };
        let ineligible = MemoEligibility::new(certified_pure, grants);
        let broken_posture = VerificationPosture::Quorum {
            k: 0,
            builders: BTreeSet::new(),
        };
        let offer = SharedMemoOffer {
            value,
            receipts: Vec::new(),
        };
        prop_assert_eq!(
            admit_offer(
                &ineligible,
                &broken_posture,
                &TrustLedger::new(),
                &audit_seed,
                &bad_key,
                &offer
            ),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );
    }

    #[test]
    fn trusted_builder_serves_exact_bytes_and_rejects_mutations_or_spot_checks(
        key_bytes in any::<[u8; 32]>(),
        value in arb_memo_value(),
        extra_byte in any::<u8>(),
        mutate_output in any::<bool>(),
        builder_seed in 1u8..=200u8,
        audit_seed in any::<[u8; 32]>(),
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let sk = builder_key(builder_seed);
        let vk = sk.verifying_key().to_bytes();
        let receipt = sign_value(&sk, &key_hex, &value).unwrap();

        let honest_offer = SharedMemoOffer {
            value: value.clone(),
            receipts: vec![receipt.clone()],
        };

        let posture_serve = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([vk]),
            spot_check_per_mille: 0,
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture_serve,
                &TrustLedger::new(),
                &audit_seed,
                &key_hex,
                &honest_offer
            ),
            SharedAdmission::Serve {
                vouched_by: vec![vk],
            }
        );

        let posture_always_spot = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([vk]),
            spot_check_per_mille: 1000,
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture_always_spot,
                &TrustLedger::new(),
                &audit_seed,
                &key_hex,
                &honest_offer
            ),
            SharedAdmission::Reconstruct(ReconstructReason::SpotCheck)
        );

        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &VerificationPosture::AlwaysReconstruct,
                &TrustLedger::new(),
                &audit_seed,
                &key_hex,
                &honest_offer
            ),
            SharedAdmission::Reconstruct(ReconstructReason::PostureRequiresIt)
        );

        // Mutating either output or next_snapshot prevents serving
        let mut tampered = value;
        if mutate_output {
            tampered.output.push(extra_byte);
        } else {
            tampered.next_snapshot.push(extra_byte);
        }
        let swapped_offer = SharedMemoOffer {
            value: tampered,
            receipts: vec![receipt],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture_serve,
                &TrustLedger::new(),
                &audit_seed,
                &key_hex,
                &swapped_offer
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    #[test]
    fn quorum_requires_k_distinct_builders_and_audit_quarantines_liars(
        key_bytes in any::<[u8; 32]>(),
        truth in arb_memo_value(),
        extra_byte in any::<u8>(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let sk1 = builder_key(11);
        let sk2 = builder_key(22);
        let sk3 = builder_key(33);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        let vk3 = sk3.verifying_key().to_bytes();
        let builders = BTreeSet::from([vk1, vk2, vk3]);

        let quorum_two = VerificationPosture::Quorum {
            k: 2,
            builders: builders.clone(),
        };

        // Duplicate receipts from one builder cannot satisfy k = 2
        let r1 = sign_value(&sk1, &key_hex, &truth).unwrap();
        let dup_offer = SharedMemoOffer {
            value: truth.clone(),
            receipts: vec![r1.clone(), r1.clone()],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &quorum_two,
                &TrustLedger::new(),
                &audit_seed,
                &key_hex,
                &dup_offer
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoQuorum)
        );

        // Two distinct builders satisfy k = 2
        let r2 = sign_value(&sk2, &key_hex, &truth).unwrap();
        let quorum_offer = SharedMemoOffer {
            value: truth.clone(),
            receipts: vec![r1.clone(), r2],
        };
        match admit_offer(
            &pure_eligibility(),
            &quorum_two,
            &TrustLedger::new(),
            &audit_seed,
            &key_hex,
            &quorum_offer,
        ) {
            SharedAdmission::Serve { vouched_by } => {
                prop_assert_eq!(vouched_by.len(), 2);
                prop_assert!(vouched_by.contains(&vk1));
                prop_assert!(vouched_by.contains(&vk2));
            }
            other => prop_assert!(false, "expected Serve, got {other:?}"),
        }

        // Auditing a lying receipt from sk3 quarantines sk3 permanently while confirming sk1
        let mut lie = truth.clone();
        lie.output.push(extra_byte);
        let lie_receipt = sign_value(&sk3, &key_hex, &lie).unwrap();
        let mixed_offer = SharedMemoOffer {
            value: lie,
            receipts: vec![r1, lie_receipt.clone()],
        };
        let mut ledger = TrustLedger::new();
        let outcome = audit_offer(&mut ledger, &key_hex, &truth, &mixed_offer).unwrap();
        prop_assert!(outcome.confirmed.contains(&vk1));
        prop_assert_eq!(outcome.quarantined.len(), 1);
        prop_assert!(ledger.is_quarantined(&vk3));
        prop_assert!(!ledger.is_quarantined(&vk1));

        // Quarantined builder can no longer vouch for future offers
        let single_trusted = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([vk3]),
            spot_check_per_mille: 0,
        };
        let future_offer = SharedMemoOffer {
            value: truth.clone(),
            receipts: vec![sign_value(&sk3, &key_hex, &truth).unwrap()],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &single_trusted,
                &ledger,
                &audit_seed,
                &key_hex,
                &future_offer
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    #[test]
    fn malformed_postures_are_refused(
        key_bytes in any::<[u8; 32]>(),
        bad_rate in 1001u16..=u16::MAX,
        value in arb_memo_value(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let offer = SharedMemoOffer {
            value,
            receipts: Vec::new(),
        };
        let vk = builder_key(7).verifying_key().to_bytes();

        let bad_postures = [
            VerificationPosture::TrustedBuilder {
                builders: BTreeSet::new(),
                spot_check_per_mille: 0,
            },
            VerificationPosture::TrustedBuilder {
                builders: BTreeSet::from([vk]),
                spot_check_per_mille: bad_rate,
            },
            VerificationPosture::Quorum {
                k: 0,
                builders: BTreeSet::from([vk]),
            },
            VerificationPosture::Quorum {
                k: 2,
                builders: BTreeSet::from([vk]),
            },
        ];

        for posture in &bad_postures {
            prop_assert_eq!(
                admit_offer(
                    &pure_eligibility(),
                    posture,
                    &TrustLedger::new(),
                    &audit_seed,
                    &key_hex,
                    &offer
                ),
                SharedAdmission::Refuse(RefuseReason::BadPosture)
            );
        }
    }
}
