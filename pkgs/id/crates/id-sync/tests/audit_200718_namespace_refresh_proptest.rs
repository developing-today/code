//! Property-based tests for `id_sync::namespace_refresh` (#22006).
//!
//! Covers jittered refresh determinism and boundary saturation, `Singleflight`
//! FIFO waiter release and key isolation, `offline_answer` staleness badge
//! boundaries, and `SignedSnapshot` / `SnapshotHolder` admission round-trips
//! and refusal paths.
//!
//! ABI boundary note (Refs #20792, Refs #20785): This host-side property test
//! suite executes strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no `extern "C"`,
//! `roc_fx_*`, or `#[no_mangle]` FFI exports.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE,
    SNAPSHOT_VERSION, SignedSnapshot, Singleflight, SnapshotError, SnapshotHolder, Staleness,
    Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

fn bindings_strategy() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    prop::collection::btree_map(
        "[a-z][a-z0-9_-]{0,12}",
        prop::collection::vec(any::<u8>(), 0..24),
        0..8,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn refresh_at_is_deterministic_bounded_and_within_jitter_window(
        granted_at in 0u64..=u64::MAX / 2,
        ttl_ms in 2u64..=u64::MAX / 4,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);
        prop_assert!(first < granted_at + ttl_ms);

        let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
        let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
        let min_delay = u64::try_from(centre.saturating_sub(spread)).unwrap_or(u64::MAX);
        let max_delay = u64::try_from((centre + spread).min(u128::from(ttl_ms - 1))).unwrap_or(u64::MAX);
        let actual_delay = first - granted_at;
        prop_assert!(actual_delay >= min_delay);
        prop_assert!(actual_delay <= max_delay);
    }

    #[test]
    fn refresh_at_handles_extreme_boundaries_without_overflow(
        granted_at in prop_oneof![Just(0u64), Just(u64::MAX - 5), Just(u64::MAX)],
        ttl_ms in prop_oneof![Just(0u64), Just(1u64), Just(2u64), Just(u64::MAX)],
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let at = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert!(at >= granted_at);
        if ttl_ms <= 1 {
            prop_assert_eq!(at, granted_at);
        }
    }

    #[test]
    fn singleflight_tracks_leaders_waiters_and_fifo_landing(
        ops in prop::collection::vec((any::<bool>(), 0u8..4), 1..48),
    ) {
        let mut sf: Singleflight<u8> = Singleflight::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut expected_waiter: u64 = 0;

        for (is_join, key) in ops {
            if is_join {
                let flight = sf.join(&key);
                if let Some(waiters) = model.get_mut(&key) {
                    prop_assert_eq!(flight, Flight::Wait(expected_waiter));
                    waiters.push(expected_waiter);
                    expected_waiter += 1;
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
    fn offline_answer_badges_staleness_and_saturates_age(
        verified_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        now in any::<u64>(),
        value in any::<u64>(),
    ) {
        prop_assert_eq!(offline_answer::<u64>(None, now), None);

        let verified = Verified {
            value,
            verified_at,
            ttl_ms,
        };
        let answer = offline_answer(Some(&verified), now).unwrap();
        prop_assert_eq!(answer.value, value);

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
        prop_assert_eq!(answer.staleness, expected_staleness);
    }

    #[test]
    fn signed_snapshot_roundtrip_and_strictly_increasing_generation(
        seed in any::<[u8; 32]>(),
        registry in "[a-z][a-z0-9-]{1,12}",
        gen1 in 0u64..1_000_000,
        delta in 1u64..1_000_000,
        bindings1 in bindings_strategy(),
        bindings2 in bindings_strategy(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert_eq!(holder.held(), None);

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings1,
        };
        let signed1 = snap1.sign(&key).unwrap();
        prop_assert_eq!(signed1.digest, *blake3::hash(&signed1.blob).as_bytes());
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1).unwrap(), &snap1);

        // Same generation must be rejected without mutating held state.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + delta,
            bindings: bindings2,
        };
        let signed2 = snap2.sign(&key).unwrap();
        prop_assert_eq!(holder.admit(&signed2.digest, &signed2).unwrap(), &snap2);

        // Older generation must be rejected without rolling back held state.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap2));
    }

    #[test]
    fn signed_snapshot_refuses_tampering_wrong_key_and_wrong_registry(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        registry in "[a-z][a-z0-9-]{1,10}",
        generation in 0u64..10_000,
        bindings in bindings_strategy(),
    ) {
        prop_assume!(seed != other_seed);
        let key = SigningKey::from_bytes(&seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        let snap = NamespaceSnapshot {
            registry: registry.clone(),
            generation,
            bindings: bindings.clone(),
        };
        let signed = snap.sign(&key).unwrap();

        // Wrong expected digest -> DigestMismatch.
        let mut wrong_expected = signed.digest;
        wrong_expected[0] ^= 0xff;
        prop_assert_eq!(
            holder.admit(&wrong_expected, &signed),
            Err(SnapshotError::DigestMismatch)
        );

        // Tampered blob -> DigestMismatch.
        let mut tampered_blob = signed.clone();
        if let Some(last) = tampered_blob.blob.last_mut() {
            *last ^= 0x01;
        }
        prop_assert_eq!(
            holder.admit(&signed.digest, &tampered_blob),
            Err(SnapshotError::DigestMismatch)
        );

        // Wrong signing key -> BadSignature.
        let forged = snap.sign(&other_key).unwrap();
        prop_assert_eq!(
            holder.admit(&forged.digest, &forged),
            Err(SnapshotError::BadSignature)
        );

        // Wrong registry -> WrongRegistry.
        let foreign = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation,
            bindings,
        };
        let foreign_signed = foreign.sign(&key).unwrap();
        prop_assert_eq!(
            holder.admit(&foreign_signed.digest, &foreign_signed),
            Err(SnapshotError::WrongRegistry)
        );

        // No refusal may populate the holder.
        prop_assert_eq!(holder.held(), None);
    }
}

#[test]
fn snapshot_too_large_and_error_display_invariants() {
    assert_eq!(SNAPSHOT_VERSION, 1);
    let key = SigningKey::from_bytes(&[9; 32]);
    let mut holder = SnapshotHolder::new("atlas".to_owned(), key.verifying_key());
    let oversized = SignedSnapshot {
        blob: vec![0u8; MAX_SNAPSHOT_BYTES + 1],
        digest: [0u8; 32],
        signature: [0u8; 64],
    };
    assert_eq!(
        holder.admit(&oversized.digest, &oversized),
        Err(SnapshotError::TooLarge)
    );
    assert_eq!(holder.held(), None);

    for err in [
        SnapshotError::TooLarge,
        SnapshotError::DigestMismatch,
        SnapshotError::BadSignature,
        SnapshotError::Malformed,
        SnapshotError::WrongRegistry,
        SnapshotError::NotNewer,
    ] {
        assert!(!err.to_string().is_empty());
    }
}
