//! Property-based tests for `id_sync::namespace_refresh` (#4406, #25105).
//!
//! Covers jittered `refresh_at` bounds and determinism, `Singleflight` waiter
//! coalescing and re-entry, `offline_answer` lease/stale boundaries, and
//! `NamespaceSnapshot::sign` / `SnapshotHolder::admit` verification and refusal paths.

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, NamespaceSnapshot, OfflineAnswer, Singleflight, SnapshotError, SnapshotHolder,
    Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;
use std::collections::BTreeMap;

fn arb_ascii_name() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

proptest! {
    #[test]
    fn refresh_at_stays_within_lease_and_is_deterministic(
        granted_at in 0_u64..(u64::MAX - 1_000_000),
        ttl_ms in 2_u64..=1_000_000,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);
        prop_assert!(first < granted_at + ttl_ms);

        // Degenerate 0 ms and 1 ms leases refresh immediately at granted_at.
        prop_assert_eq!(refresh_at(granted_at, 0, &requester, &name), granted_at);
        prop_assert_eq!(refresh_at(granted_at, 1, &requester, &name), granted_at);
    }

    #[test]
    fn singleflight_coalesces_waiters_and_clears_on_land(
        key in any::<u64>(),
        waiters in 0_usize..=12,
    ) {
        let mut sf: Singleflight<u64> = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);
        prop_assert!(!sf.in_flight(&key));

        prop_assert_eq!(sf.join(&key), Flight::Lead);
        prop_assert!(sf.in_flight(&key));
        prop_assert_eq!(sf.len(), 1);
        prop_assert!(!sf.is_empty());

        let mut expected = Vec::with_capacity(waiters);
        for _ in 0..waiters {
            match sf.join(&key) {
                Flight::Wait(id) => expected.push(id),
                Flight::Lead => return Err(TestCaseError::fail("expected Flight::Wait")),
            }
        }
        prop_assert!(expected.windows(2).all(|w| w[0] < w[1]));

        let landed = sf.land(&key);
        prop_assert_eq!(landed, expected);
        prop_assert!(!sf.in_flight(&key));
        prop_assert!(sf.is_empty());

        // Landing an idle key is a no-op, and the next join leads a new flight.
        prop_assert!(sf.land(&key).is_empty());
        prop_assert_eq!(sf.join(&key), Flight::Lead);
    }

    #[test]
    fn offline_answer_badges_within_lease_and_stale_accurately(
        value in any::<u64>(),
        verified_at in 0_u64..(u64::MAX - 100_000),
        ttl_ms in 1_u64..=50_000,
        extra_ms in 0_u64..=50_000,
    ) {
        prop_assert_eq!(offline_answer::<u64>(None, verified_at), None);

        let verified = Verified {
            value,
            verified_at,
            ttl_ms,
        };

        // Strictly inside lease -> WithinLease.
        let inside_age = ttl_ms - 1;
        prop_assert_eq!(
            offline_answer(Some(&verified), verified_at + inside_age),
            Some(OfflineAnswer {
                value,
                staleness: Staleness::WithinLease { age_ms: inside_age },
            })
        );

        // At or past lease -> Stale.
        let stale_age = ttl_ms + extra_ms;
        prop_assert_eq!(
            offline_answer(Some(&verified), verified_at + stale_age),
            Some(OfflineAnswer {
                value,
                staleness: Staleness::Stale { age_ms: stale_age },
            })
        );
    }

    #[test]
    fn signed_snapshot_admit_enforces_digest_signature_registry_and_monotonic_generation(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        registry in arb_ascii_name(),
        generation in 1_u64..(u64::MAX - 1),
        bindings in prop::collection::btree_map(
            arb_ascii_name(),
            prop::collection::vec(any::<u8>(), 0..=24),
            0..=6
        ),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert_eq!(holder.held(), None);

        let snap = NamespaceSnapshot {
            registry: registry.clone(),
            generation,
            bindings: bindings.clone(),
        };
        let Ok(signed) = snap.sign(&key) else {
            return Err(TestCaseError::fail("valid snapshot should sign"));
        };

        // Digest mismatch refuses without mutating state.
        let mut bad_digest = signed.digest;
        bad_digest[0] ^= 0xff;
        prop_assert_eq!(
            holder.admit(&bad_digest, &signed),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert_eq!(holder.held(), None);

        // Tampered signature refuses with BadSignature.
        let mut bad_sig = signed.clone();
        bad_sig.signature[0] ^= 0xff;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        // Wrong signing key refuses with BadSignature when keys differ.
        if other_seed != seed {
            let other_key = SigningKey::from_bytes(&other_seed);
            if let Ok(other_signed) = snap.sign(&other_key) {
                prop_assert_eq!(
                    holder.admit(&other_signed.digest, &other_signed),
                    Err(SnapshotError::BadSignature)
                );
            }
        }

        // Wrong registry refuses with WrongRegistry.
        let wrong_reg_snap = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation,
            bindings: BTreeMap::new(),
        };
        if let Ok(wrong_reg_signed) = wrong_reg_snap.sign(&key) {
            prop_assert_eq!(
                holder.admit(&wrong_reg_signed.digest, &wrong_reg_signed),
                Err(SnapshotError::WrongRegistry)
            );
        }

        // Valid snapshot is admitted.
        prop_assert_eq!(holder.admit(&signed.digest, &signed), Ok(&snap));
        prop_assert_eq!(holder.held(), Some(&snap));

        // Same or older generation is refused with NotNewer.
        prop_assert_eq!(
            holder.admit(&signed.digest, &signed),
            Err(SnapshotError::NotNewer)
        );
        let older = NamespaceSnapshot {
            registry: registry.clone(),
            generation: generation - 1,
            bindings: bindings.clone(),
        };
        if let Ok(older_signed) = older.sign(&key) {
            prop_assert_eq!(
                holder.admit(&older_signed.digest, &older_signed),
                Err(SnapshotError::NotNewer)
            );
        }

        // Strictly newer generation replaces the held snapshot.
        let newer = NamespaceSnapshot {
            registry,
            generation: generation + 1,
            bindings,
        };
        let Ok(newer_signed) = newer.sign(&key) else {
            return Err(TestCaseError::fail("newer snapshot should sign"));
        };
        prop_assert_eq!(holder.admit(&newer_signed.digest, &newer_signed), Ok(&newer));
        prop_assert_eq!(holder.held(), Some(&newer));
    }
}
