//! Property-based audit tests for [`id_sync::namespace_refresh`].
//!
//! Covers `refresh_at` determinism, jitter bounds, strict pre-expiry, and
//! saturation; `Singleflight` leader/waiter coalescing and re-entry;
//! `offline_answer` staleness transitions and clock-skew clamping; and
//! `NamespaceSnapshot` / `SnapshotHolder` signing, monotonic generation, and
//! rollback atomicity on every error path.
//!
//! Refs #22006.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_refresh_at_determinism_jitter_bounds_and_saturation(
        granted_at in 0u64..=(u64::MAX / 2),
        ttl_ms in 2u64..=10_000_000u64,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);
        prop_assert!(t1 >= granted_at);
        prop_assert!(t1 < granted_at.saturating_add(ttl_ms));

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let min_delay = u64::try_from(centre.saturating_sub(spread)).unwrap_or(u64::MAX);
        let max_delay =
            u64::try_from((centre + spread).min(u128::from(ttl_ms.saturating_sub(1))))
                .unwrap_or(u64::MAX);
        let delay = t1.saturating_sub(granted_at);
        prop_assert!(delay >= min_delay && delay <= max_delay);
    }

    #[test]
    fn prop_refresh_at_extreme_and_tiny_ttl_saturation(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let t = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert!(t >= granted_at);
        if ttl_ms <= 1 {
            prop_assert_eq!(t, granted_at);
        }
    }

    #[test]
    fn prop_singleflight_coalescing_arrival_order_and_reentry(
        key_a in "[a-z]{1,8}",
        key_b in "[a-z]{1,8}",
        waiters_a in 0usize..=10usize,
        waiters_b in 0usize..=10usize,
    ) {
        prop_assume!(key_a != key_b);
        let mut sf = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);

        prop_assert_eq!(sf.join(&key_a), Flight::Lead);
        prop_assert!(sf.in_flight(&key_a));
        prop_assert_eq!(sf.len(), 1);

        let mut expected_a = Vec::with_capacity(waiters_a);
        for _ in 0..waiters_a {
            match sf.join(&key_a) {
                Flight::Wait(id) => expected_a.push(id),
                Flight::Lead => prop_assert!(false, "subsequent caller must wait"),
            }
        }
        prop_assert!(expected_a.windows(2).all(|pair| pair[0] < pair[1]));

        prop_assert_eq!(sf.join(&key_b), Flight::Lead);
        prop_assert_eq!(sf.len(), 2);
        let mut expected_b = Vec::with_capacity(waiters_b);
        for _ in 0..waiters_b {
            match sf.join(&key_b) {
                Flight::Wait(id) => expected_b.push(id),
                Flight::Lead => prop_assert!(false, "subsequent caller on key_b must wait"),
            }
        }

        prop_assert_eq!(sf.land(&key_a), expected_a);
        prop_assert!(!sf.in_flight(&key_a));
        prop_assert!(sf.in_flight(&key_b));
        prop_assert!(sf.land(&key_a).is_empty());

        prop_assert_eq!(sf.join(&key_a), Flight::Lead);
        prop_assert_eq!(sf.land(&key_b), expected_b);
        prop_assert!(sf.land(&key_a).is_empty());
        prop_assert!(sf.is_empty());
    }

    #[test]
    fn prop_offline_answer_staleness_boundary_and_clock_skew(
        value in "[a-z0-9_-]{1,16}",
        verified_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
    ) {
        let none_answer: Option<_> = offline_answer::<String>(None, now);
        prop_assert!(none_answer.is_none());

        let verified = Verified {
            value: value.clone(),
            verified_at,
            ttl_ms,
        };
        let answer = offline_answer(Some(&verified), now);
        prop_assert!(answer.is_some());
        if let Some(ans) = answer {
            prop_assert_eq!(ans.value, value);
            let expected_age = now.saturating_sub(verified_at);
            if expected_age < ttl_ms {
                prop_assert_eq!(ans.staleness, Staleness::WithinLease { age_ms: expected_age });
            } else {
                prop_assert_eq!(ans.staleness, Staleness::Stale { age_ms: expected_age });
            }
        }
    }

    #[test]
    fn prop_signed_snapshot_admit_monotonicity_and_error_paths(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        registry in "[a-z][a-z0-9-]{1,12}",
        gen1 in 1u64..=10_000u64,
        gen_delta in 1u64..=10_000u64,
        entries in prop::collection::btree_map("[a-z]{1,8}", prop::collection::vec(any::<u8>(), 0..=16), 0..=6),
    ) {
        prop_assume!(seed != other_seed);
        let key = SigningKey::from_bytes(&seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: entries.clone(),
        };
        let signed1 = snap1.sign(&key);
        prop_assert!(signed1.is_ok());
        let signed1 = match signed1 {
            Ok(s) => s,
            Err(_) => return Ok(()),
        };

        // Wrong expected digest is refused before touching holder state.
        let mut wrong_digest = signed1.digest;
        wrong_digest[0] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&wrong_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert!(holder.held().is_none());

        // Bad signature is refused.
        let mut bad_sig = signed1.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );
        prop_assert!(holder.held().is_none());

        // Valid admission succeeds.
        let admitted = holder.admit(&signed1.digest, &signed1);
        prop_assert_eq!(admitted, Ok(&snap1));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Same generation is refused with NotNewer and preserves held snapshot.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Wrong registry signed by the same key is refused with WrongRegistry.
        let wrong_reg_snap = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation: gen1.saturating_add(gen_delta),
            bindings: BTreeMap::new(),
        };
        if let Ok(wrong_reg_signed) = wrong_reg_snap.sign(&key) {
            prop_assert_eq!(
                holder.admit(&wrong_reg_signed.digest, &wrong_reg_signed),
                Err(SnapshotError::WrongRegistry)
            );
            prop_assert_eq!(holder.held(), Some(&snap1));
        }

        // Snapshot signed by a different key is refused with BadSignature.
        let snap2 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1.saturating_add(gen_delta),
            bindings: entries,
        };
        if let Ok(wrong_key_signed) = snap2.sign(&other_key) {
            prop_assert_eq!(
                holder.admit(&wrong_key_signed.digest, &wrong_key_signed),
                Err(SnapshotError::BadSignature)
            );
            prop_assert_eq!(holder.held(), Some(&snap1));
        }

        // Strictly newer valid snapshot replaces the held snapshot.
        if let Ok(signed2) = snap2.sign(&key) {
            prop_assert_eq!(holder.admit(&signed2.digest, &signed2), Ok(&snap2));
            prop_assert_eq!(holder.held(), Some(&snap2));
        }
    }
}
