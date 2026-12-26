//! Property-based tests for `id_sync::namespace_refresh` (Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, NamespaceSnapshot, Singleflight, SnapshotError, SnapshotHolder, Staleness, Verified,
    offline_answer, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn refresh_at_is_deterministic_and_strictly_before_expiry(
        granted_at in 0u64..=1_000_000_000,
        ttl_ms in 2u64..=1_000_000,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);
        prop_assert!(t1 >= granted_at);
        prop_assert!(t1 < granted_at + ttl_ms);
    }

    #[test]
    fn singleflight_leads_once_and_lands_waiters_in_order(
        key in "[a-z0-9._-]{1,16}",
        waiter_count in 0usize..=16,
    ) {
        let mut sf = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);
        prop_assert!(!sf.in_flight(&key));

        prop_assert_eq!(sf.join(&key), Flight::Lead);
        prop_assert!(sf.in_flight(&key));
        prop_assert_eq!(sf.len(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match sf.join(&key) {
                Flight::Wait(id) => expected_waiters.push(id),
                Flight::Lead => prop_assert!(false, "second join must wait"),
            }
        }
        for pair in expected_waiters.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let landed = sf.land(&key);
        prop_assert_eq!(landed, expected_waiters);
        prop_assert!(sf.is_empty());
        prop_assert!(!sf.in_flight(&key));
        prop_assert!(sf.land(&key).is_empty());
    }

    #[test]
    fn offline_answer_badges_within_lease_vs_stale(
        value in any::<u64>(),
        verified_at in 0u64..=1_000_000,
        ttl_ms in 1u64..=100_000,
        now in 0u64..=1_200_000,
    ) {
        prop_assert_eq!(offline_answer::<u64>(None, now), None);

        let verified = Verified {
            value,
            verified_at,
            ttl_ms,
        };
        let ans = offline_answer(Some(&verified), now).unwrap();
        prop_assert_eq!(ans.value, value);

        let age_ms = now.saturating_sub(verified_at);
        if age_ms < ttl_ms {
            prop_assert_eq!(ans.staleness, Staleness::WithinLease { age_ms });
        } else {
            prop_assert_eq!(ans.staleness, Staleness::Stale { age_ms });
        }
    }

    #[test]
    fn snapshot_holder_enforces_digest_signature_registry_and_generation(
        key_seed in any::<[u8; 32]>(),
        gen1 in 1u64..=10_000,
        delta in 1u64..=1_000,
        bindings in prop::collection::btree_map("[a-z0-9_-]{1,10}", prop::collection::vec(any::<u8>(), 0..=16), 0..=4),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut holder = SnapshotHolder::new("reg-main".to_owned(), key.verifying_key());
        prop_assert_eq!(holder.held(), None);

        let snap1 = NamespaceSnapshot {
            registry: "reg-main".to_owned(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let signed1 = snap1.sign(&key).unwrap();

        // Wrong expected digest is rejected.
        let mut wrong_digest = signed1.digest;
        wrong_digest[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&wrong_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );

        // Tampered signature is rejected.
        let mut bad_sig = signed1.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&signed1.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        // Valid snapshot is admitted; replay of same generation is NotNewer.
        let admitted = holder.admit(&signed1.digest, &signed1).unwrap().clone();
        prop_assert_eq!(admitted, snap1);
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Err(SnapshotError::NotNewer));

        // Snapshot for another registry is rejected.
        let other_reg = NamespaceSnapshot {
            registry: "reg-other".to_owned(),
            generation: gen1 + delta,
            bindings: BTreeMap::new(),
        };
        let signed_other = other_reg.sign(&key).unwrap();
        prop_assert_eq!(
            holder.admit(&signed_other.digest, &signed_other),
            Err(SnapshotError::WrongRegistry)
        );

        // Strictly newer generation for the same registry replaces held snapshot.
        let snap2 = NamespaceSnapshot {
            registry: "reg-main".to_owned(),
            generation: gen1 + delta,
            bindings,
        };
        let signed2 = snap2.sign(&key).unwrap();
        let admitted2 = holder.admit(&signed2.digest, &signed2).unwrap().clone();
        prop_assert_eq!(admitted2, snap2);
        prop_assert_eq!(holder.held().map(|s| s.generation), Some(gen1 + delta));
    }
}
