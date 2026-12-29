//! Property-based tests for `id_sync::namespace_refresh` (jittered refresh
//! timing, singleflight coalescing, offline staleness badges, and signed
//! namespace snapshot admission).
//!
//! Refs #22006

use std::collections::BTreeMap;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::namespace_refresh::{
    Flight, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, SignedSnapshot, Singleflight, SnapshotError,
    SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

#[derive(Clone, Copy, Debug)]
enum FlightOp {
    Join(u8),
    Land(u8),
}

fn arb_flight_op() -> impl Strategy<Value = FlightOp> {
    prop_oneof![
        (0u8..4).prop_map(FlightOp::Join),
        (0u8..4).prop_map(FlightOp::Land),
    ]
}

fn arb_bindings() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    prop::collection::btree_map(
        "[a-z0-9_.-]{1,16}",
        prop::collection::vec(any::<u8>(), 0..=24),
        0..=8,
    )
}

#[test]
fn snapshot_admit_rejects_oversized_blob_before_digest_check() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let mut holder = SnapshotHolder::new("atlas".to_owned(), key.verifying_key());
    let oversized = SignedSnapshot {
        blob: vec![0u8; MAX_SNAPSHOT_BYTES + 1],
        digest: [0u8; 32],
        signature: [0u8; 64],
    };
    assert_eq!(
        holder.admit(&[1u8; 32], &oversized),
        Err(SnapshotError::TooLarge)
    );
    assert_eq!(holder.held(), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn refresh_at_handles_extremes_and_stays_in_jitter_window(
        granted_at in prop_oneof![Just(0u64), 1u64..=10_000_000_000, Just(u64::MAX)],
        ttl_ms in prop_oneof![Just(0u64), Just(1u64), 2u64..=10_000_000_000, Just(u64::MAX)],
        requester in arb_bytes32(),
        name in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);

        if ttl_ms <= 1 {
            prop_assert_eq!(first, granted_at);
        } else if let Some(expiry) = granted_at.checked_add(ttl_ms) {
            prop_assert!(first < expiry);
        }
    }

    #[test]
    fn singleflight_model_matches_lead_wait_and_land_order(
        ops in prop::collection::vec(arb_flight_op(), 1..=64),
    ) {
        let mut sf: Singleflight<u8> = Singleflight::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut last_waiter: Option<u64> = None;

        for op in ops {
            match op {
                FlightOp::Join(key) => {
                    let actual = sf.join(&key);
                    if let Some(waiters) = model.get_mut(&key) {
                        match actual {
                            Flight::Wait(id) => {
                                if let Some(prev) = last_waiter {
                                    prop_assert!(id > prev);
                                }
                                last_waiter = Some(id);
                                waiters.push(id);
                            }
                            Flight::Lead => {
                                return Err(TestCaseError::fail("expected Wait on active key"));
                            }
                        }
                    } else {
                        prop_assert_eq!(actual, Flight::Lead);
                        model.insert(key, Vec::new());
                    }
                }
                FlightOp::Land(key) => {
                    let actual = sf.land(&key);
                    let expected = model.remove(&key).unwrap_or_default();
                    prop_assert_eq!(actual, expected);
                }
            }

            prop_assert_eq!(sf.len(), model.len());
            prop_assert_eq!(sf.is_empty(), model.is_empty());
            for k in 0u8..4 {
                prop_assert_eq!(sf.in_flight(&k), model.contains_key(&k));
            }
        }
    }

    #[test]
    fn offline_answer_badges_staleness_and_saturates_clock_skew(
        value in "[a-z0-9_-]{0,16}",
        verified_at in any::<u64>(),
        ttl_ms in prop_oneof![Just(0u64), 1u64..=10_000_000, Just(u64::MAX)],
        now in any::<u64>(),
    ) {
        prop_assert_eq!(offline_answer::<String>(None, now), None);

        let last = Verified {
            value: value.clone(),
            verified_at,
            ttl_ms,
        };
        let Some(answer) = offline_answer(Some(&last), now) else {
            return Err(TestCaseError::fail("Some(Verified) must yield Some(OfflineAnswer)"));
        };
        prop_assert_eq!(answer.value, value);

        let expected_age = now.saturating_sub(verified_at);
        let expected_staleness = if expected_age < ttl_ms {
            Staleness::WithinLease {
                age_ms: expected_age,
            }
        } else {
            Staleness::Stale {
                age_ms: expected_age,
            }
        };
        prop_assert_eq!(answer.staleness, expected_staleness);
    }

    #[test]
    fn snapshot_sign_admit_roundtrip_and_strict_generation_monotonicity(
        seed in arb_bytes32(),
        registry in "[a-z0-9_-]{1,16}",
        bindings_a in arb_bindings(),
        bindings_b in arb_bindings(),
        g1 in any::<u64>(),
        g2 in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: g1,
            bindings: bindings_a,
        };
        let Ok(signed1) = snap1.sign(&key) else {
            return Err(TestCaseError::fail("sign failed for snap1"));
        };
        prop_assert_eq!(signed1.digest, *blake3::hash(&signed1.blob).as_bytes());

        let admitted1 = holder.admit(&signed1.digest, &signed1);
        prop_assert_eq!(admitted1, Ok(&snap1));
        prop_assert_eq!(holder.held(), Some(&snap1));

        let snap2 = NamespaceSnapshot {
            registry,
            generation: g2,
            bindings: bindings_b,
        };
        let Ok(signed2) = snap2.sign(&key) else {
            return Err(TestCaseError::fail("sign failed for snap2"));
        };
        let admitted2 = holder.admit(&signed2.digest, &signed2);
        if g2 > g1 {
            prop_assert_eq!(admitted2, Ok(&snap2));
            prop_assert_eq!(holder.held(), Some(&snap2));
        } else {
            prop_assert_eq!(admitted2, Err(SnapshotError::NotNewer));
            prop_assert_eq!(holder.held(), Some(&snap1));
        }
    }

    #[test]
    fn snapshot_admit_refuses_digest_mismatch_bad_sig_wrong_registry_and_malformed(
        seed_a in arb_bytes32(),
        seed_b in arb_bytes32(),
        bindings in arb_bindings(),
        sig_idx in 0usize..64,
        bit in 0u8..8,
        invalid_cbor_tail in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut holder = SnapshotHolder::new("primary".to_owned(), key_a.verifying_key());

        let snap = NamespaceSnapshot {
            registry: "primary".to_owned(),
            generation: 1,
            bindings: bindings.clone(),
        };
        let Ok(signed) = snap.sign(&key_a) else {
            return Err(TestCaseError::fail("sign failed"));
        };

        // 1. Expected digest mismatch.
        let mut wrong_expected = signed.digest;
        wrong_expected[0] ^= 1;
        prop_assert_eq!(
            holder.admit(&wrong_expected, &signed),
            Err(SnapshotError::DigestMismatch)
        );

        // 2. Signature bit flip.
        let mut bad_sig = signed.clone();
        bad_sig.signature[sig_idx] ^= 1u8 << bit;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        // 3. Different signing key.
        if key_b.verifying_key() != key_a.verifying_key() {
            let Ok(other_signed) = snap.sign(&key_b) else {
                return Err(TestCaseError::fail("other sign failed"));
            };
            prop_assert_eq!(
                holder.admit(&other_signed.digest, &other_signed),
                Err(SnapshotError::BadSignature)
            );
        }

        // 4. Validly signed invalid CBOR blob (0xff break byte is never valid CBOR).
        let mut bad_blob = vec![0xffu8];
        bad_blob.extend_from_slice(&invalid_cbor_tail);
        let bad_digest = *blake3::hash(&bad_blob).as_bytes();
        let mut msg = b"id-sync/namespace-snapshot/v1\0".to_vec();
        msg.extend_from_slice(&bad_digest);
        let bad_cbor_signed = SignedSnapshot {
            blob: bad_blob,
            digest: bad_digest,
            signature: key_a.sign(&msg).to_bytes(),
        };
        prop_assert_eq!(
            holder.admit(&bad_digest, &bad_cbor_signed),
            Err(SnapshotError::Malformed)
        );

        // 5. Wrong registry.
        let foreign = NamespaceSnapshot {
            registry: "secondary".to_owned(),
            generation: 1,
            bindings,
        };
        let Ok(foreign_signed) = foreign.sign(&key_a) else {
            return Err(TestCaseError::fail("foreign sign failed"));
        };
        prop_assert_eq!(
            holder.admit(&foreign_signed.digest, &foreign_signed),
            Err(SnapshotError::WrongRegistry)
        );

        // Atomicity: none of the refused admissions mutated holder state.
        prop_assert_eq!(holder.held(), None);
    }
}
