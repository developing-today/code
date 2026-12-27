#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum SfOp {
    Join(u8),
    Land(u8),
}

fn sf_op_strategy() -> impl Strategy<Value = SfOp> {
    prop_oneof![
        (0u8..6u8).prop_map(SfOp::Join),
        (0u8..6u8).prop_map(SfOp::Land),
    ]
}

fn bindings_strategy() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    proptest::collection::btree_map(
        "[a-z0-9._-]{1,16}",
        proptest::collection::vec(any::<u8>(), 0..32),
        0..8,
    )
}

proptest! {
    #[test]
    fn refresh_at_is_deterministic_and_bounded(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);

        if ttl_ms <= 1 {
            prop_assert_eq!(first, granted_at);
        } else if let Some(expiry) = granted_at.checked_add(ttl_ms) {
            prop_assert!(first < expiry);
            let delay = u128::from(first - granted_at);
            let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
            let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
            prop_assert!(delay >= centre.saturating_sub(spread));
            prop_assert!(delay <= centre.saturating_add(spread).min(u128::from(ttl_ms - 1)));
        }
    }

    #[test]
    fn singleflight_matches_reference_model(ops in proptest::collection::vec(sf_op_strategy(), 0..80)) {
        let mut sf = Singleflight::<u8>::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut next_id = 0u64;

        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);

        for op in ops {
            match op {
                SfOp::Join(k) => {
                    let got = sf.join(&k);
                    if let Some(waiters) = model.get_mut(&k) {
                        let expected = next_id;
                        next_id += 1;
                        waiters.push(expected);
                        prop_assert_eq!(got, Flight::Wait(expected));
                    } else {
                        model.insert(k, Vec::new());
                        prop_assert_eq!(got, Flight::Lead);
                    }
                }
                SfOp::Land(k) => {
                    let got = sf.land(&k);
                    let expected = model.remove(&k).unwrap_or_default();
                    prop_assert_eq!(got, expected);
                }
            }
            prop_assert_eq!(sf.len(), model.len());
            prop_assert_eq!(sf.is_empty(), model.is_empty());
            for probe in 0u8..6u8 {
                prop_assert_eq!(sf.in_flight(&probe), model.contains_key(&probe));
            }
        }
    }

    #[test]
    fn offline_answer_badges_fresh_and_stale_accurately(
        value in proptest::collection::vec(any::<u8>(), 0..32),
        verified_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
    ) {
        prop_assert_eq!(offline_answer::<Vec<u8>>(None, now), None);

        let verified = Verified {
            value: value.clone(),
            verified_at,
            ttl_ms,
        };
        let answer = offline_answer(Some(&verified), now).unwrap();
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
    fn signed_snapshot_monotonic_generation_and_atomic_refusals(
        registry in "[a-z][a-z0-9-]{0,15}",
        other_registry in "[a-z][a-z0-9-]{0,15}",
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        gen1 in 0u64..=100_000u64,
        delta in 1u64..=10_000u64,
        bindings1 in bindings_strategy(),
        bindings2 in bindings_strategy(),
        flip_idx in any::<usize>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings1,
        };
        let signed1 = snap1.sign(&key).unwrap();
        prop_assert_eq!(signed1.digest, *blake3::hash(&signed1.blob).as_bytes());

        // Admit initial snapshot.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Ok(&snap1));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Same generation must be rejected as NotNewer without mutating held state.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Err(SnapshotError::NotNewer));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Tampered blob must fail DigestMismatch before signature check.
        let mut tampered = signed1.clone();
        let idx = flip_idx % tampered.blob.len();
        tampered.blob[idx] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&signed1.digest, &tampered),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Wrong expected_digest must fail DigestMismatch.
        let mut wrong_expected = signed1.digest;
        wrong_expected[0] ^= 0xff;
        prop_assert_eq!(
            holder.admit(&wrong_expected, &signed1),
            Err(SnapshotError::DigestMismatch)
        );

        // Wrong signing key must fail BadSignature (when key differs).
        if other_seed != key_seed {
            let other_key = SigningKey::from_bytes(&other_seed);
            let forged = snap1.sign(&other_key).unwrap();
            prop_assert_eq!(
                holder.admit(&forged.digest, &forged),
                Err(SnapshotError::BadSignature)
            );
        }

        // Wrong registry name must fail WrongRegistry (when registry differs).
        if other_registry != registry {
            let foreign = NamespaceSnapshot {
                registry: other_registry,
                generation: gen1.saturating_add(delta),
                bindings: bindings2.clone(),
            };
            let foreign_signed = foreign.sign(&key).unwrap();
            prop_assert_eq!(
                holder.admit(&foreign_signed.digest, &foreign_signed),
                Err(SnapshotError::WrongRegistry)
            );
            prop_assert_eq!(holder.held(), Some(&snap1));
        }

        // Strictly newer generation succeeds and replaces held snapshot.
        let gen2 = gen1.saturating_add(delta);
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen2,
            bindings: bindings2,
        };
        let signed2 = snap2.sign(&key).unwrap();
        prop_assert_eq!(holder.admit(&signed2.digest, &signed2), Ok(&snap2));
        prop_assert_eq!(holder.held(), Some(&snap2));

        // Earlier generation is rejected as NotNewer.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Err(SnapshotError::NotNewer));
        prop_assert_eq!(holder.held(), Some(&snap2));
    }
}
