//! Property-based audit tests for `id_sync::namespace_refresh` (Run 69, Refs #4406).
//!
//! Covers `refresh_at` determinism, jitter window, and `u64::MAX` saturation;
//! `Singleflight` leader/waiter ordering and flight cleanup; `offline_answer`
//! age and staleness boundary; and `NamespaceSnapshot`/`SnapshotHolder`
//! signing, admission, monotonicity, and fail-closed rollback semantics.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_refresh_at_deterministic_and_bounded(
        granted_at in 0u64..=10_000_000u64,
        ttl_ms in 2u64..=10_000_000u64,
        requester in any::<[u8; 32]>(),
        name in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);
        prop_assert!(t1 >= granted_at);
        prop_assert!(t1 < granted_at + ttl_ms);

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let lo = centre.saturating_sub(spread);
        let hi = (centre + spread).min(u128::from(ttl_ms - 1));
        let delay = u128::from(t1 - granted_at);
        prop_assert!(delay >= lo && delay <= hi);
    }

    #[test]
    fn prop_refresh_at_saturates_at_u64_max(
        slack in 0u64..=1_000u64,
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        let granted_at = u64::MAX - slack;
        let t = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert!(t >= granted_at);
        let zero_ttl = refresh_at(granted_at, 0, &requester, &name);
        prop_assert_eq!(zero_ttl, granted_at);
    }

    #[test]
    fn prop_singleflight_lead_wait_land_invariants(
        ops in proptest::collection::vec((0u8..=1u8, 0u8..=5u8), 1..=64),
    ) {
        let mut sf: Singleflight<u8> = Singleflight::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut last_waiter: Option<u64> = None;

        for (op, key) in ops {
            if op == 0 {
                let flight = sf.join(&key);
                if let Some(waiters) = model.get_mut(&key) {
                    match flight {
                        Flight::Wait(id) => {
                            if let Some(prev) = last_waiter {
                                prop_assert!(id > prev);
                            }
                            last_waiter = Some(id);
                            waiters.push(id);
                        }
                        Flight::Lead => {
                            prop_assert!(false, "expected Wait for in-flight key");
                        }
                    }
                } else {
                    prop_assert_eq!(flight, Flight::Lead);
                    model.insert(key, Vec::new());
                }
            } else {
                let landed = sf.land(&key);
                let expected = model.remove(&key).unwrap_or_default();
                prop_assert_eq!(landed, expected);
            }

            prop_assert_eq!(sf.len(), model.len());
            prop_assert_eq!(sf.is_empty(), model.is_empty());
            prop_assert_eq!(sf.in_flight(&key), model.contains_key(&key));
        }
    }

    #[test]
    fn prop_offline_answer_staleness_and_age(
        value in any::<u64>(),
        verified_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
    ) {
        prop_assert_eq!(offline_answer::<u64>(None, now), None);

        let verified = Verified {
            value,
            verified_at,
            ttl_ms,
        };
        let ans = match offline_answer(Some(&verified), now) {
            Some(a) => a,
            None => {
                prop_assert!(false, "expected Some(OfflineAnswer)");
                return Ok(());
            }
        };
        prop_assert_eq!(ans.value, value);
        let expected_age = now.saturating_sub(verified_at);
        if expected_age < ttl_ms {
            prop_assert_eq!(ans.staleness, Staleness::WithinLease { age_ms: expected_age });
        } else {
            prop_assert_eq!(ans.staleness, Staleness::Stale { age_ms: expected_age });
        }
    }

    #[test]
    fn prop_signed_snapshot_admit_monotonicity_and_refusals(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        gen1 in 1u64..=10_000u64,
        delta in 1u64..=10_000u64,
        bindings in proptest::collection::btree_map("[a-z0-9]{1,8}", proptest::collection::vec(any::<u8>(), 0..=16), 0..=8),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        prop_assume!(key_a.verifying_key() != key_b.verifying_key());

        let mut holder = SnapshotHolder::new("reg-main".to_owned(), key_a.verifying_key());
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: "reg-main".to_owned(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let signed1 = match snap1.sign(&key_a) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign failed: {:?}", err);
                return Ok(());
            }
        };

        // Digest mismatch leaves holder untouched
        let mut wrong_digest = signed1.digest;
        wrong_digest[0] ^= 0xFF;
        prop_assert_eq!(holder.admit(&wrong_digest, &signed1), Err(SnapshotError::DigestMismatch));
        prop_assert!(holder.held().is_none());

        // Bad signature (wrong key) leaves holder untouched
        let signed_wrong_key = match snap1.sign(&key_b) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign with key_b failed: {:?}", err);
                return Ok(());
            }
        };
        prop_assert_eq!(
            holder.admit(&signed_wrong_key.digest, &signed_wrong_key),
            Err(SnapshotError::BadSignature)
        );
        prop_assert!(holder.held().is_none());

        // Wrong registry rejected
        let wrong_reg = NamespaceSnapshot {
            registry: "reg-other".to_owned(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        if let Ok(signed_wrong_reg) = wrong_reg.sign(&key_a) {
            prop_assert_eq!(
                holder.admit(&signed_wrong_reg.digest, &signed_wrong_reg),
                Err(SnapshotError::WrongRegistry)
            );
            prop_assert!(holder.held().is_none());
        }

        // Valid admit succeeds
        let admitted1 = match holder.admit(&signed1.digest, &signed1) {
            Ok(s) => s.clone(),
            Err(err) => {
                prop_assert!(false, "valid admit failed: {:?}", err);
                return Ok(());
            }
        };
        prop_assert_eq!(&admitted1, &snap1);

        // Same generation refused as NotNewer
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Err(SnapshotError::NotNewer));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Strictly newer generation succeeds
        let snap2 = NamespaceSnapshot {
            registry: "reg-main".to_owned(),
            generation: gen1 + delta,
            bindings,
        };
        if let Ok(signed2) = snap2.sign(&key_a) {
            prop_assert_eq!(holder.admit(&signed2.digest, &signed2), Ok(&snap2));
            prop_assert_eq!(holder.held(), Some(&snap2));
        }
    }
}
