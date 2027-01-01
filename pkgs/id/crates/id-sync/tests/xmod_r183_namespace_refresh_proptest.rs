//! Property-based tests for `id_sync::namespace_refresh` jittered refresh
//! scheduling, singleflight coalescing, offline staleness badging, and signed
//! namespace snapshot admission invariants.
//!
//! Producer batch: `gemini-id-sync-audit-r183` (`Refs #22006`).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn refresh_at_is_deterministic_and_within_jitter_bounds(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);
        prop_assert!(t1 >= granted_at);
        prop_assert!(t1 <= granted_at.saturating_add(ttl_ms));

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let latest = u128::from(ttl_ms.saturating_sub(1));
        let min_delay = u64::try_from(centre.saturating_sub(spread).min(latest)).unwrap_or(u64::MAX);
        let max_delay = u64::try_from((centre + spread).min(latest)).unwrap_or(u64::MAX);

        prop_assert!(t1 >= granted_at.saturating_add(min_delay));
        prop_assert!(t1 <= granted_at.saturating_add(max_delay));

        if ttl_ms >= 2 {
            if let Some(expiry) = granted_at.checked_add(ttl_ms) {
                prop_assert!(t1 < expiry);
            }
        }
    }

    #[test]
    fn singleflight_coalesces_waiters_in_fifo_order_and_isolates_keys(
        key_a in "[a-z]{1,8}",
        key_b in "[a-z]{1,8}",
        waiters_a in 0usize..=12usize,
        waiters_b in 0usize..=12usize,
    ) {
        prop_assume!(key_a != key_b);
        let mut sf = Singleflight::<String>::new();
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);

        prop_assert_eq!(sf.join(&key_a), Flight::Lead);
        prop_assert!(sf.in_flight(&key_a));
        prop_assert!(!sf.in_flight(&key_b));

        let mut expected_a = Vec::new();
        for _ in 0..waiters_a {
            let Flight::Wait(id) = sf.join(&key_a) else {
                return Err(TestCaseError::fail("subsequent join on active key must wait"));
            };
            expected_a.push(id);
        }

        prop_assert_eq!(sf.join(&key_b), Flight::Lead);
        prop_assert_eq!(sf.len(), 2);

        let mut expected_b = Vec::new();
        for _ in 0..waiters_b {
            let Flight::Wait(id) = sf.join(&key_b) else {
                return Err(TestCaseError::fail("subsequent join on key_b must wait"));
            };
            expected_b.push(id);
        }

        prop_assert_eq!(sf.land(&key_a), expected_a);
        prop_assert!(!sf.in_flight(&key_a));
        prop_assert!(sf.in_flight(&key_b));
        prop_assert!(sf.land(&key_a).is_empty());

        prop_assert_eq!(sf.land(&key_b), expected_b);
        prop_assert!(sf.is_empty());
    }

    #[test]
    fn offline_answer_badges_within_lease_vs_stale_at_exact_boundary(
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
        let Some(answer) = offline_answer(Some(&verified), now) else {
            return Err(TestCaseError::fail("Some(verified) must yield Some(OfflineAnswer)"));
        };
        prop_assert_eq!(answer.value, value);

        let expected_age = now.saturating_sub(verified_at);
        if expected_age < ttl_ms {
            prop_assert_eq!(answer.staleness, Staleness::WithinLease { age_ms: expected_age });
        } else {
            prop_assert_eq!(answer.staleness, Staleness::Stale { age_ms: expected_age });
        }
    }

    #[test]
    fn snapshot_holder_admits_strictly_increasing_generations_only(
        secret in any::<[u8; 32]>(),
        registry in "[a-z0-9._-]{1,16}",
        gen1 in 0u64..1_000_000u64,
        step in 1u64..10_000u64,
        bindings1 in prop::collection::btree_map("[a-z]{1,8}", prop::collection::vec(any::<u8>(), 0..=16), 0..=4),
        bindings2 in prop::collection::btree_map("[a-z]{1,8}", prop::collection::vec(any::<u8>(), 0..=16), 0..=4),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert_eq!(holder.held(), None);

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings1,
        };
        let Ok(signed1) = snap1.sign(&key) else {
            return Err(TestCaseError::fail("snap1 failed to sign"));
        };

        let Ok(admitted1) = holder.admit(&signed1.digest, &signed1) else {
            return Err(TestCaseError::fail("first valid snapshot must be admitted"));
        };
        prop_assert_eq!(admitted1, &snap1);
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Same generation must be rejected as NotNewer without mutating held
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Strictly higher generation is admitted
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + step,
            bindings: bindings2,
        };
        let Ok(signed2) = snap2.sign(&key) else {
            return Err(TestCaseError::fail("snap2 failed to sign"));
        };
        let Ok(admitted2) = holder.admit(&signed2.digest, &signed2) else {
            return Err(TestCaseError::fail("newer valid snapshot must be admitted"));
        };
        prop_assert_eq!(admitted2, &snap2);
        prop_assert_eq!(holder.held(), Some(&snap2));

        // Older generation after newer is rejected as NotNewer
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap2));
    }

    #[test]
    fn snapshot_holder_rejects_digest_signature_and_registry_mismatches(
        secret in any::<[u8; 32]>(),
        other_secret in any::<[u8; 32]>(),
        registry in "[a-z0-9._-]{1,12}",
        other_registry in "[a-z0-9._-]{1,12}",
        gen_num in any::<u64>(),
        flip_mask in 1u8..=u8::MAX,
        sig_idx in 0usize..64usize,
    ) {
        prop_assume!(registry != other_registry);
        let key = SigningKey::from_bytes(&secret);
        let other_key = SigningKey::from_bytes(&other_secret);
        prop_assume!(key.verifying_key() != other_key.verifying_key());

        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        let snap = NamespaceSnapshot {
            registry,
            generation: gen_num,
            bindings: BTreeMap::new(),
        };
        let Ok(signed) = snap.sign(&key) else {
            return Err(TestCaseError::fail("snap failed to sign"));
        };

        // Digest mismatch
        let mut wrong_digest = signed.digest;
        wrong_digest[0] ^= flip_mask;
        prop_assert_eq!(
            holder.admit(&wrong_digest, &signed),
            Err(SnapshotError::DigestMismatch)
        );

        // Tampered signature
        let mut bad_sig = signed.clone();
        bad_sig.signature[sig_idx] ^= flip_mask;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        // Signed with wrong key
        let Ok(wrong_key_signed) = snap.sign(&other_key) else {
            return Err(TestCaseError::fail("wrong-key snap failed to sign"));
        };
        prop_assert_eq!(
            holder.admit(&wrong_key_signed.digest, &wrong_key_signed),
            Err(SnapshotError::BadSignature)
        );

        // Wrong registry
        let other_snap = NamespaceSnapshot {
            registry: other_registry,
            generation: gen_num,
            bindings: BTreeMap::new(),
        };
        let Ok(other_reg_signed) = other_snap.sign(&key) else {
            return Err(TestCaseError::fail("other-registry snap failed to sign"));
        };
        prop_assert_eq!(
            holder.admit(&other_reg_signed.digest, &other_reg_signed),
            Err(SnapshotError::WrongRegistry)
        );

        // None of the refusals mutated holder state
        prop_assert_eq!(holder.held(), None);
    }
}
