//! Property-based audit tests for [`id_sync::namespace_refresh`] (run 20261229-152747).
//!
//! Covers `refresh_at` determinism, saturation bounds, and jitter spread;
//! `Singleflight` lead/wait/land ordering and isolation; `offline_answer`
//! lease/staleness boundary semantics; and `NamespaceSnapshot`/`SnapshotHolder`
//! signing, admission, monotonicity, and tamper rejection paths.
//!
//! Refs #22006, #4406.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, NamespaceSnapshot, Singleflight, SnapshotError, SnapshotHolder, Staleness, Verified,
    offline_answer, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn refresh_at_is_deterministic_and_within_lease_bounds(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);
        let deadline = granted_at.saturating_add(ttl_ms);
        prop_assert!(first <= deadline);
        if ttl_ms >= 2 && granted_at <= u64::MAX - ttl_ms {
            prop_assert!(first < deadline);
        }
    }

    #[test]
    fn refresh_at_zero_ttl_equals_granted_at(
        granted_at in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        prop_assert_eq!(refresh_at(granted_at, 0, &requester, &name), granted_at);
    }

    #[test]
    fn singleflight_leads_once_orders_waiters_and_clears_on_land(
        key_a in "[a-z0-9_-]{1,16}",
        key_b_suffix in "[a-z0-9_-]{1,8}",
        waiters_a in 0usize..=8,
        waiters_b in 0usize..=8,
    ) {
        let key_b = format!("{key_a}-other-{key_b_suffix}");
        let mut flight = Singleflight::<String>::new();
        prop_assert!(flight.is_empty());
        prop_assert_eq!(flight.len(), 0);

        prop_assert_eq!(flight.join(&key_a), Flight::Lead);
        prop_assert!(flight.in_flight(&key_a));
        prop_assert!(!flight.in_flight(&key_b));
        prop_assert_eq!(flight.len(), 1);

        let mut expected_a = Vec::with_capacity(waiters_a);
        for _ in 0..waiters_a {
            match flight.join(&key_a) {
                Flight::Wait(token) => expected_a.push(token),
                Flight::Lead => return Err(TestCaseError::fail("expected Wait for key_a")),
            }
        }

        prop_assert_eq!(flight.join(&key_b), Flight::Lead);
        prop_assert_eq!(flight.len(), 2);

        let mut expected_b = Vec::with_capacity(waiters_b);
        for _ in 0..waiters_b {
            match flight.join(&key_b) {
                Flight::Wait(token) => expected_b.push(token),
                Flight::Lead => return Err(TestCaseError::fail("expected Wait for key_b")),
            }
        }

        for pair in expected_a.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
        for pair in expected_b.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let landed_a = flight.land(&key_a);
        prop_assert_eq!(landed_a, expected_a);
        prop_assert!(!flight.in_flight(&key_a));
        prop_assert!(flight.in_flight(&key_b));
        prop_assert_eq!(flight.len(), 1);

        // Landing an already-cleared key is a safe no-op.
        prop_assert!(flight.land(&key_a).is_empty());

        let landed_b = flight.land(&key_b);
        prop_assert_eq!(landed_b, expected_b);
        prop_assert!(flight.is_empty());
        prop_assert_eq!(flight.len(), 0);
    }

    #[test]
    fn offline_answer_classifies_staleness_without_overflow(
        value in any::<u64>(),
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
    ) {
        let verified = Verified {
            value,
            verified_at: granted_at,
            ttl_ms,
        };
        let Some(answer) = offline_answer(Some(&verified), now) else {
            return Err(TestCaseError::fail("expected Some(OfflineAnswer)"));
        };
        prop_assert_eq!(answer.value, value);

        let expected_age = now.saturating_sub(granted_at);
        if expected_age < ttl_ms {
            prop_assert_eq!(answer.staleness, Staleness::WithinLease { age_ms: expected_age });
        } else {
            prop_assert_eq!(answer.staleness, Staleness::Stale { age_ms: expected_age });
        }
    }

    #[test]
    fn snapshot_holder_admits_increasing_generations_and_rejects_tampering(
        key_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        registry in "[a-z0-9.-]{1,24}",
        gen1 in 0u64..=100_000,
        gen_delta in 1u64..=100_000,
        binding_name in "[a-z0-9_-]{1,16}",
        binding_val in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        prop_assume!(key_seed != wrong_seed);
        let signing = SigningKey::from_bytes(&key_seed);
        let wrong_signing = SigningKey::from_bytes(&wrong_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), signing.verifying_key());
        prop_assert!(holder.held().is_none());

        let mut bindings = BTreeMap::new();
        bindings.insert(binding_name.clone(), binding_val.clone());
        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings,
        };
        let signed1 = snap1
            .sign(&signing)
            .map_err(|err| TestCaseError::fail(format!("sign snap1 failed: {err}")))?;

        // Wrong expected digest is rejected and leaves state untouched.
        let mut bad_digest = signed1.digest;
        bad_digest[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&bad_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert!(holder.held().is_none());

        // Wrong signing key is rejected as BadSignature.
        let signed_wrong_key = snap1
            .sign(&wrong_signing)
            .map_err(|err| TestCaseError::fail(format!("sign wrong key failed: {err}")))?;
        prop_assert_eq!(
            holder.admit(&signed_wrong_key.digest, &signed_wrong_key),
            Err(SnapshotError::BadSignature)
        );
        prop_assert!(holder.held().is_none());

        // Wrong registry signed by the trusted key is rejected as WrongRegistry.
        let wrong_registry_snap = NamespaceSnapshot {
            registry: format!("{registry}.other"),
            generation: gen1,
            bindings: BTreeMap::new(),
        };
        let signed_wrong_reg = wrong_registry_snap
            .sign(&signing)
            .map_err(|err| TestCaseError::fail(format!("sign wrong reg failed: {err}")))?;
        prop_assert_eq!(
            holder.admit(&signed_wrong_reg.digest, &signed_wrong_reg),
            Err(SnapshotError::WrongRegistry)
        );
        prop_assert!(holder.held().is_none());

        // Valid first snapshot is admitted.
        let admitted1 = holder
            .admit(&signed1.digest, &signed1)
            .map_err(|err| TestCaseError::fail(format!("admit snap1 failed: {err}")))?;
        prop_assert_eq!(admitted1, &snap1);

        // Re-admitting same generation fails with NotNewer and preserves held snapshot.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Strictly newer generation succeeds.
        let mut bindings2 = BTreeMap::new();
        bindings2.insert(binding_name, binding_val);
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + gen_delta,
            bindings: bindings2,
        };
        let signed2 = snap2
            .sign(&signing)
            .map_err(|err| TestCaseError::fail(format!("sign snap2 failed: {err}")))?;
        let admitted2 = holder
            .admit(&signed2.digest, &signed2)
            .map_err(|err| TestCaseError::fail(format!("admit snap2 failed: {err}")))?;
        prop_assert_eq!(admitted2, &snap2);
        prop_assert_eq!(holder.held(), Some(&snap2));
    }
}

#[test]
fn offline_answer_none_returns_none() {
    assert!(offline_answer::<u64>(None, 0).is_none());
    assert!(offline_answer::<u64>(None, u64::MAX).is_none());
}

#[test]
fn snapshot_error_display_messages_are_non_empty_and_unique() {
    let errors = [
        SnapshotError::TooLarge,
        SnapshotError::DigestMismatch,
        SnapshotError::BadSignature,
        SnapshotError::Malformed,
        SnapshotError::WrongRegistry,
        SnapshotError::NotNewer,
    ];
    let mut messages = BTreeSet::new();
    for err in errors {
        let msg = format!("{err}");
        assert!(!msg.is_empty());
        assert!(messages.insert(msg));
    }
    assert_eq!(messages.len(), errors.len());
}
