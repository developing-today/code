//! Property-based tests for `id_sync::namespace_refresh` jittered scheduling,
//! singleflight coalescing, offline staleness badges, and signed snapshots
//! (Run 197, Refs #22006).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, OfflineAnswer,
    REFRESH_CENTRE_PER_MILLE, SNAPSHOT_VERSION, Singleflight, SnapshotError, SnapshotHolder,
    Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

#[test]
fn namespace_refresh_constants_and_error_display_are_non_empty() {
    assert_eq!(REFRESH_CENTRE_PER_MILLE, 750);
    assert_eq!(JITTER_PER_MILLE, 200);
    assert_eq!(MAX_SNAPSHOT_BYTES, 16 * 1024 * 1024);
    assert_eq!(SNAPSHOT_VERSION, 1);

    let errors = [
        SnapshotError::TooLarge,
        SnapshotError::DigestMismatch,
        SnapshotError::BadSignature,
        SnapshotError::Malformed,
        SnapshotError::WrongRegistry,
        SnapshotError::NotNewer,
    ];
    for err in errors {
        assert!(!err.to_string().is_empty());
    }
}

proptest! {
    #[test]
    fn refresh_at_is_deterministic_within_jitter_band_and_before_expiry(
        granted_at in 0u64..1_000_000_000_000u64,
        ttl_ms in 2u64..1_000_000_000u64,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let t1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let t2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(t1, t2);
        prop_assert!(t1 >= granted_at);
        prop_assert!(t1 < granted_at + ttl_ms);

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let latest = u128::from(ttl_ms - 1);
        let min_delay = centre.saturating_sub(spread).min(latest) as u64;
        let max_delay = centre.saturating_add(spread).min(latest) as u64;
        let delay = t1 - granted_at;
        prop_assert!(delay >= min_delay);
        prop_assert!(delay <= max_delay);
    }

    #[test]
    fn refresh_at_handles_zero_ttl_and_u64_max_saturation(
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..32),
        ttl_ms in any::<u64>(),
        granted_at in any::<u64>(),
    ) {
        prop_assert_eq!(refresh_at(granted_at, 0, &requester, &name), granted_at);
        prop_assert_eq!(refresh_at(u64::MAX, ttl_ms, &requester, &name), u64::MAX);
    }

    #[test]
    fn singleflight_coalesces_waiters_in_fifo_order_and_clears_on_land(
        keys in prop::collection::vec("[a-z]{1,4}", 1..40),
    ) {
        let mut sf: Singleflight<String> = Singleflight::new();
        prop_assert!(sf.is_empty());

        let mut expected_waiters: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        let mut prev_waiter: Option<u64> = None;

        for key in &keys {
            let flight = sf.join(key);
            if let Some(waiters) = expected_waiters.get_mut(key) {
                match flight {
                    Flight::Wait(id) => {
                        if let Some(prev) = prev_waiter {
                            prop_assert!(id > prev);
                        }
                        prev_waiter = Some(id);
                        waiters.push(id);
                    }
                    Flight::Lead => {
                        return Err(TestCaseError::fail("duplicate Lead for in-flight key"));
                    }
                }
            } else {
                prop_assert_eq!(flight, Flight::Lead);
                expected_waiters.insert(key.clone(), Vec::new());
            }
            prop_assert!(sf.in_flight(key));
            prop_assert_eq!(sf.len(), expected_waiters.len());
        }

        for (key, expected) in expected_waiters {
            let landed = sf.land(&key);
            prop_assert_eq!(landed, expected);
            prop_assert!(!sf.in_flight(&key));
            // Landing again is a no-op returning an empty waiter list.
            prop_assert!(sf.land(&key).is_empty());
            // Next join after land starts a fresh flight as leader.
            prop_assert_eq!(sf.join(&key), Flight::Lead);
            prop_assert!(sf.land(&key).is_empty());
        }
        prop_assert!(sf.is_empty());
    }

    #[test]
    fn offline_answer_badges_fresh_and_stale_at_exact_ttl_boundary(
        value in prop::collection::vec(any::<u8>(), 0..32),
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
        prop_assert_eq!(
            offline_answer(Some(&verified), now),
            Some(OfflineAnswer {
                value,
                staleness: expected_staleness,
            })
        );
    }

    #[test]
    fn signed_snapshot_admit_enforces_digest_signature_registry_and_generation(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        registry in "[a-z0-9.-]{2,16}",
        gen1 in 0u64..1_000_000u64,
        delta in 1u64..10_000u64,
        bindings in prop::collection::btree_map("[a-z0-9_-]{1,12}", prop::collection::vec(any::<u8>(), 0..16), 0..8),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let signed1 = snap1
            .sign(&key)
            .map_err(|e| TestCaseError::fail(format!("sign snap1 failed: {e}")))?;

        // Mismatched expected digest must be refused without mutating held state.
        let mut bad_digest = signed1.digest;
        bad_digest[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&bad_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert!(holder.held().is_none());

        // Tampered signature must be refused with BadSignature.
        let mut bad_sig = signed1.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );
        prop_assert!(holder.held().is_none());

        // Wrong registry must be refused with WrongRegistry.
        let wrong_reg_snap = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let wrong_reg_signed = wrong_reg_snap
            .sign(&key)
            .map_err(|e| TestCaseError::fail(format!("sign wrong_reg failed: {e}")))?;
        prop_assert_eq!(
            holder.admit(&wrong_reg_signed.digest, &wrong_reg_signed),
            Err(SnapshotError::WrongRegistry)
        );

        // Wrong signing key (when distinct) must be refused with BadSignature.
        if other_seed != key_seed {
            let other_key = SigningKey::from_bytes(&other_seed);
            let other_signed = snap1
                .sign(&other_key)
                .map_err(|e| TestCaseError::fail(format!("sign other_key failed: {e}")))?;
            prop_assert_eq!(
                holder.admit(&other_signed.digest, &other_signed),
                Err(SnapshotError::BadSignature)
            );
        }

        // Valid snap1 is admitted.
        let admitted1 = holder
            .admit(&signed1.digest, &signed1)
            .map_err(|e| TestCaseError::fail(format!("admit snap1 failed: {e}")))?;
        prop_assert_eq!(admitted1, &snap1);

        // Re-admitting same generation is refused with NotNewer.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );

        // Strictly newer generation replaces held snapshot.
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + delta,
            bindings,
        };
        let signed2 = snap2
            .sign(&key)
            .map_err(|e| TestCaseError::fail(format!("sign snap2 failed: {e}")))?;
        let admitted2 = holder
            .admit(&signed2.digest, &signed2)
            .map_err(|e| TestCaseError::fail(format!("admit snap2 failed: {e}")))?;
        prop_assert_eq!(admitted2, &snap2);
        prop_assert_eq!(holder.held(), Some(&snap2));
    }
}
