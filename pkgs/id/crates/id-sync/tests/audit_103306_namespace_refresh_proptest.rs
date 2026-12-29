#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::namespace_refresh`] (Run 126).
//!
//! Covers `refresh_at` determinism, jitter window bounds, strict pre-expiry
//! guarantee, and `u64` saturation; `offline_answer` `WithinLease`/`Stale`
//! badge boundaries; `Singleflight` leader/waiter FIFO ordering; and
//! `NamespaceSnapshot::sign` / `SnapshotHolder::admit` fail-closed digest,
//! signature, registry, and monotonic-generation enforcement.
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
    #[test]
    fn refresh_at_bounds_determinism_and_offline_staleness_badge(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..64),
        now in any::<u64>(),
        value in any::<u32>(),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);
        prop_assert!(t1 >= granted_at);

        if ttl_ms >= 2
            && let Some(expiry) = granted_at.checked_add(ttl_ms)
        {
            prop_assert!(t1 < expiry);
            let delay = u128::from(t1 - granted_at);
            let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
            let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
            let min_delay = centre.saturating_sub(spread);
            let max_delay = (centre + spread).min(u128::from(ttl_ms - 1));
            prop_assert!(delay >= min_delay && delay <= max_delay);
        }

        prop_assert_eq!(offline_answer(None::<&Verified<u32>>, now), None);

        let verified = Verified {
            value,
            verified_at: granted_at,
            ttl_ms,
        };
        let answer = offline_answer(Some(&verified), now).unwrap();
        prop_assert_eq!(answer.value, value);
        let age_ms = now.saturating_sub(granted_at);
        if age_ms < ttl_ms {
            prop_assert_eq!(answer.staleness, Staleness::WithinLease { age_ms });
        } else {
            prop_assert_eq!(answer.staleness, Staleness::Stale { age_ms });
        }
    }

    #[test]
    fn singleflight_lead_wait_order_and_snapshot_holder_fail_closed(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        registry in "[a-z0-9._-]{1,16}",
        gen1 in 1u64..10_000,
        gen_delta in 1u64..1_000,
        bindings in prop::collection::btree_map(
            "[a-z0-9_-]{1,12}",
            prop::collection::vec(any::<u8>(), 0..32),
            0..8,
        ),
        waiter_count in 0usize..16,
    ) {
        prop_assume!(key_seed != other_seed);

        // Singleflight: one leader per key, FIFO waiter release on land.
        let mut sf = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.join(&registry), Flight::Lead);
        prop_assert!(sf.in_flight(&registry));
        prop_assert_eq!(sf.len(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match sf.join(&registry) {
                Flight::Wait(id) => expected_waiters.push(id),
                Flight::Lead => prop_assert!(false, "expected Flight::Wait for in-flight key"),
            }
        }
        prop_assert_eq!(sf.land(&registry), expected_waiters);
        prop_assert!(sf.is_empty());
        prop_assert!(sf.land(&registry).is_empty());

        // SignedSnapshot + SnapshotHolder fail-closed verification and monotonic generations.
        let reg_key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), reg_key.verifying_key());
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let signed1 = snap1.sign(&reg_key).unwrap();

        let mut wrong_digest = signed1.digest;
        wrong_digest[0] ^= 0xff;
        prop_assert_eq!(
            holder.admit(&wrong_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );

        let wrong_signer = snap1.sign(&other_key).unwrap();
        prop_assert_eq!(
            holder.admit(&wrong_signer.digest, &wrong_signer),
            Err(SnapshotError::BadSignature)
        );

        let mut bad_sig = signed1.clone();
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        let wrong_reg = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation: gen1,
            bindings: BTreeMap::new(),
        }
        .sign(&reg_key)
        .unwrap();
        prop_assert_eq!(
            holder.admit(&wrong_reg.digest, &wrong_reg),
            Err(SnapshotError::WrongRegistry)
        );
        prop_assert!(holder.held().is_none());

        // First valid snapshot is admitted; replay or older generation is refused.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Ok(&snap1));
        prop_assert_eq!(holder.held(), Some(&snap1));
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );

        let older = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1 - 1,
            bindings: BTreeMap::new(),
        }
        .sign(&reg_key)
        .unwrap();
        prop_assert_eq!(
            holder.admit(&older.digest, &older),
            Err(SnapshotError::NotNewer)
        );

        // Strictly newer generation replaces the held snapshot.
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + gen_delta,
            bindings,
        };
        let signed2 = snap2.sign(&reg_key).unwrap();
        prop_assert_eq!(holder.admit(&signed2.digest, &signed2), Ok(&snap2));
        prop_assert_eq!(holder.held(), Some(&snap2));
    }
}
