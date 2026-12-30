//! Property-based tests for `id_sync::namespace_refresh` (#22006, #4406).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_refresh_at_determinism_and_strict_pre_expiry_window(
        granted_at in 0u64..=10_000_000_000u64,
        ttl_ms in 2u64..=10_000_000_000u64,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);
        prop_assert!(first < granted_at.saturating_add(ttl_ms));

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let delay = u128::from(first.saturating_sub(granted_at));
        let lo = centre.saturating_sub(spread);
        let hi = (centre + spread).min(u128::from(ttl_ms.saturating_sub(1)));
        prop_assert!(delay >= lo.min(hi));
        prop_assert!(delay <= hi);
    }

    #[test]
    fn proptest_singleflight_lead_wait_fifo_and_land_lifecycle(
        ops in prop::collection::vec((any::<bool>(), 0u8..4), 1..=32),
    ) {
        let mut sf: Singleflight<u8> = Singleflight::new();
        let mut oracle: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut last_waiter: Option<u64> = None;

        for (is_join, key) in ops {
            if is_join {
                let flight = sf.join(&key);
                if let Some(waiters) = oracle.get_mut(&key) {
                    match flight {
                        Flight::Wait(id) => {
                            if let Some(prev) = last_waiter {
                                prop_assert!(id > prev);
                            }
                            last_waiter = Some(id);
                            waiters.push(id);
                        }
                        Flight::Lead => {
                            prop_assert!(false, "join on active key must return Flight::Wait");
                        }
                    }
                } else {
                    prop_assert_eq!(flight, Flight::Lead);
                    oracle.insert(key, Vec::new());
                }
            } else {
                let landed = sf.land(&key);
                let expected = oracle.remove(&key).unwrap_or_default();
                prop_assert_eq!(landed, expected);
            }

            prop_assert_eq!(sf.len(), oracle.len());
            prop_assert_eq!(sf.is_empty(), oracle.is_empty());
            for k in 0u8..4 {
                prop_assert_eq!(sf.in_flight(&k), oracle.contains_key(&k));
            }
        }
    }

    #[test]
    fn proptest_offline_answer_and_snapshot_holder_monotonic_admission(
        verified_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
        key_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        gen1 in 1u64..=10_000u64,
        gen_delta in 1u64..=10_000u64,
        binding_val in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        prop_assert_eq!(offline_answer::<u32>(None, now), None);

        let verified = Verified {
            value: 42u32,
            verified_at,
            ttl_ms,
        };
        let Some(ans) = offline_answer(Some(&verified), now) else {
            prop_assert!(false, "offline_answer(Some) must return Some");
            return Ok(());
        };
        let expected_age = now.saturating_sub(verified_at);
        let expected_staleness = if expected_age < ttl_ms {
            Staleness::WithinLease { age_ms: expected_age }
        } else {
            Staleness::Stale { age_ms: expected_age }
        };
        prop_assert_eq!(ans.value, 42u32);
        prop_assert_eq!(ans.staleness, expected_staleness);

        let signing_key = SigningKey::from_bytes(&key_seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        let mut holder = SnapshotHolder::new("reg-alpha".to_owned(), signing_key.verifying_key());
        prop_assert!(holder.held().is_none());

        let mut bindings = BTreeMap::new();
        bindings.insert("atlas".to_owned(), binding_val);

        let snap1 = NamespaceSnapshot {
            registry: "reg-alpha".to_owned(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let Ok(signed1) = snap1.sign(&signing_key) else {
            prop_assert!(false, "snap1 sign must succeed");
            return Ok(());
        };

        // Wrong expected digest is refused without mutating holder.
        let mut bad_digest = signed1.digest;
        bad_digest[0] ^= 0xff;
        prop_assert_eq!(holder.admit(&bad_digest, &signed1), Err(SnapshotError::DigestMismatch));
        prop_assert!(holder.held().is_none());

        // Wrong signing key is refused with BadSignature.
        if wrong_key.verifying_key() != signing_key.verifying_key()
            && let Ok(bad_sig) = snap1.sign(&wrong_key)
        {
            prop_assert_eq!(holder.admit(&bad_sig.digest, &bad_sig), Err(SnapshotError::BadSignature));
            prop_assert!(holder.held().is_none());
        }

        // Wrong registry is refused with WrongRegistry.
        let wrong_reg = NamespaceSnapshot {
            registry: "reg-beta".to_owned(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        if let Ok(signed_wrong_reg) = wrong_reg.sign(&signing_key) {
            prop_assert_eq!(
                holder.admit(&signed_wrong_reg.digest, &signed_wrong_reg),
                Err(SnapshotError::WrongRegistry)
            );
            prop_assert!(holder.held().is_none());
        }

        // Valid gen1 is admitted.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Ok(&snap1));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Replaying gen1 is refused with NotNewer and leaves held unchanged.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Err(SnapshotError::NotNewer));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Strictly newer gen2 is admitted.
        let snap2 = NamespaceSnapshot {
            registry: "reg-alpha".to_owned(),
            generation: gen1.saturating_add(gen_delta),
            bindings,
        };
        let Ok(signed2) = snap2.sign(&signing_key) else {
            prop_assert!(false, "snap2 sign must succeed");
            return Ok(());
        };
        prop_assert_eq!(holder.admit(&signed2.digest, &signed2), Ok(&snap2));
        prop_assert_eq!(holder.held(), Some(&snap2));
    }
}
