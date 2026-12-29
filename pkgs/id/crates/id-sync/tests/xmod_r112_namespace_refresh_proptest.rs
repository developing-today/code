//! Property-based tests for [`id_sync::namespace_refresh`].
//!
//! Covers [`refresh_at`] determinism and strict pre-expiry bounds,
//! [`Singleflight`] leader/waiter FIFO arrival semantics, [`offline_answer`]
//! staleness classification, and [`NamespaceSnapshot`] / [`SnapshotHolder`]
//! signing, admission, tamper rejection, and monotonic generation invariants.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE,
    SNAPSHOT_VERSION, Singleflight, SnapshotError, SnapshotHolder, Staleness, Verified,
    offline_answer, refresh_at,
};
use proptest::prelude::*;

/// Builds a 32-byte array strategy.
fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

/// Builds a small [`NamespaceSnapshot`] for a fixed registry and generation.
fn arb_bindings() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    prop::collection::btree_map(
        "[a-z0-9._-]{1,12}",
        prop::collection::vec(any::<u8>(), 0..32),
        0..6,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn refresh_at_determinism_and_strict_pre_expiry_bounds(
        granted_at in 0u64..1_000_000_000_000u64,
        ttl_ms in 0u64..1_000_000_000u64,
        requester in arb_bytes32(),
        name in prop::collection::vec(any::<u8>(), 0..48),
    ) {
        let r1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let r2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(r1, r2);
        prop_assert!(r1 >= granted_at);

        if ttl_ms >= 2 {
            prop_assert!(r1 < granted_at.saturating_add(ttl_ms));
        }

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let min_delay = centre.saturating_sub(spread).min(u128::from(ttl_ms.saturating_sub(1)));
        let max_delay = (centre + spread).min(u128::from(ttl_ms.saturating_sub(1)));
        let actual_delay = u128::from(r1.saturating_sub(granted_at));
        prop_assert!(actual_delay >= min_delay);
        prop_assert!(actual_delay <= max_delay);
    }

    #[test]
    fn singleflight_leader_waiter_fifo_and_offline_answer_staleness(
        waiter_count in 0usize..12usize,
        verified_at in 0u64..1_000_000u64,
        ttl_ms in 0u64..100_000u64,
        now in 0u64..1_200_000u64,
        val in "[a-z0-9._-]{1,16}",
    ) {
        let mut sf: Singleflight<String> = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert_eq!(sf.len(), 0);
        prop_assert!(!sf.in_flight(&val));

        prop_assert_eq!(sf.join(&val), Flight::Lead);
        prop_assert!(sf.in_flight(&val));
        prop_assert_eq!(sf.len(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match sf.join(&val) {
                Flight::Wait(id) => expected_waiters.push(id),
                Flight::Lead => return Err(TestCaseError::fail("duplicate leader for in-flight key")),
            }
        }
        // Waiter IDs are strictly increasing.
        prop_assert!(expected_waiters.windows(2).all(|w| w[0] < w[1]));

        let landed = sf.land(&val);
        prop_assert_eq!(landed, expected_waiters);
        prop_assert!(!sf.in_flight(&val));
        prop_assert!(sf.is_empty());
        prop_assert!(sf.land(&val).is_empty());

        // Offline answer staleness classification.
        prop_assert_eq!(offline_answer::<String>(None, now), None);
        let verified = Verified {
            value: val.clone(),
            verified_at,
            ttl_ms,
        };
        let Some(ans) = offline_answer(Some(&verified), now) else {
            return Err(TestCaseError::fail("expected Some(OfflineAnswer)"));
        };
        prop_assert_eq!(ans.value, val);
        let expected_age = now.saturating_sub(verified_at);
        if expected_age < ttl_ms {
            prop_assert_eq!(ans.staleness, Staleness::WithinLease { age_ms: expected_age });
        } else {
            prop_assert_eq!(ans.staleness, Staleness::Stale { age_ms: expected_age });
        }
    }

    #[test]
    fn signed_snapshot_sign_admit_and_error_precedence_invariants(
        key_bytes in arb_bytes32(),
        registry in "[a-z0-9._-]{1,16}",
        gen1 in 1u64..100_000u64,
        gen_delta in 1u64..100_000u64,
        bindings1 in arb_bindings(),
        bindings2 in arb_bindings(),
    ) {
        prop_assert_eq!(SNAPSHOT_VERSION, 1);
        prop_assert_eq!(MAX_SNAPSHOT_BYTES, 16 * 1024 * 1024);

        let signing_key = SigningKey::from_bytes(&key_bytes);
        let verifying_key = signing_key.verifying_key();
        let mut holder = SnapshotHolder::new(registry.clone(), verifying_key);
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings1,
        };
        let Ok(signed1) = snap1.sign(&signing_key) else {
            return Err(TestCaseError::fail("NamespaceSnapshot::sign failed"));
        };

        // Digest mismatch is rejected without mutating held().
        let mut wrong_digest = signed1.digest;
        wrong_digest[0] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&wrong_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert!(holder.held().is_none());

        // Bad signature is rejected without mutating held().
        let mut bad_sig = signed1.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );
        prop_assert!(holder.held().is_none());

        // Wrong registry is rejected without mutating held().
        let other_snap = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation: gen1,
            bindings: BTreeMap::new(),
        };
        let Ok(signed_other) = other_snap.sign(&signing_key) else {
            return Err(TestCaseError::fail("other registry sign failed"));
        };
        prop_assert_eq!(
            holder.admit(&signed_other.digest, &signed_other),
            Err(SnapshotError::WrongRegistry)
        );
        prop_assert!(holder.held().is_none());

        // Valid snapshot is admitted.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Ok(&snap1));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Same generation is rejected as NotNewer without mutating held().
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Strictly newer generation replaces held().
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1.saturating_add(gen_delta),
            bindings: bindings2,
        };
        let Ok(signed2) = snap2.sign(&signing_key) else {
            return Err(TestCaseError::fail("snap2 sign failed"));
        };
        prop_assert_eq!(holder.admit(&signed2.digest, &signed2), Ok(&snap2));
        prop_assert_eq!(holder.held(), Some(&snap2));

        // All SnapshotError Display strings are non-empty.
        for err in [
            SnapshotError::TooLarge,
            SnapshotError::DigestMismatch,
            SnapshotError::BadSignature,
            SnapshotError::Malformed,
            SnapshotError::WrongRegistry,
            SnapshotError::NotNewer,
        ] {
            prop_assert!(!err.to_string().is_empty());
        }
    }
}
