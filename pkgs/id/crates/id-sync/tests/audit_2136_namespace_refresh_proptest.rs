//! Property-based tests for `id_sync::namespace_refresh` (Crate Audit 1A, Run 2136).
//!
//! Covers jittered `refresh_at` determinism and lease bounds, `Singleflight`
//! coalescing and arrival-order landing, `offline_answer` `WithinLease` vs.
//! `Stale` transitions, and `NamespaceSnapshot`/`SnapshotHolder` canonical CBOR
//! signing, strict generation monotonicity, and tamper/wrong-registry refusal.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, NamespaceSnapshot, OfflineAnswer, Singleflight, SnapshotError, SnapshotHolder,
    Staleness, Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

fn arb_bindings() -> impl Strategy<Value = BTreeMap<String, Vec<u8>>> {
    prop::collection::btree_map(
        "[a-z0-9._-]{1,16}",
        prop::collection::vec(any::<u8>(), 0..32),
        0..8,
    )
}

proptest! {
    #[test]
    fn refresh_at_is_deterministic_within_lease_and_saturates_at_u64_max(
        granted_at in 0u64..100_000_000,
        ttl_ms in 2u64..10_000_000,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);
        prop_assert!(first < granted_at.saturating_add(ttl_ms));

        // Saturation at u64::MAX must never wrap or panic.
        prop_assert_eq!(refresh_at(u64::MAX, ttl_ms, &requester, &name), u64::MAX);
    }

    #[test]
    fn singleflight_coalesces_waiters_and_clears_on_land(
        key in "[a-z0-9]{1,16}",
        waiter_count in 0usize..20,
    ) {
        let mut sf: Singleflight<String> = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert!(!sf.in_flight(&key));

        prop_assert_eq!(sf.join(&key), Flight::Lead);
        prop_assert!(sf.in_flight(&key));
        prop_assert_eq!(sf.len(), 1);

        let mut expected = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match sf.join(&key) {
                Flight::Wait(id) => {
                    if let Some(&prev) = expected.last() {
                        prop_assert!(id > prev);
                    }
                    expected.push(id);
                }
                Flight::Lead => {
                    return Err(TestCaseError::fail("expected Flight::Wait for active key"));
                }
            }
        }

        let landed = sf.land(&key);
        prop_assert_eq!(landed, expected);
        prop_assert!(!sf.in_flight(&key));
        prop_assert!(sf.is_empty());
    }

    #[test]
    fn offline_answer_transitions_from_within_lease_to_stale_at_exact_expiry(
        verified_at in 0u64..100_000_000,
        ttl_ms in 1u64..1_000_000,
        value in any::<u32>(),
    ) {
        prop_assert_eq!(offline_answer::<u32>(None, verified_at), None);

        let verified = Verified {
            value,
            verified_at,
            ttl_ms,
        };

        let last_fresh = verified_at.saturating_add(ttl_ms - 1);
        prop_assert_eq!(
            offline_answer(Some(&verified), last_fresh),
            Some(OfflineAnswer {
                value,
                staleness: Staleness::WithinLease { age_ms: ttl_ms - 1 },
            })
        );

        let exact_expiry = verified_at.saturating_add(ttl_ms);
        prop_assert_eq!(
            offline_answer(Some(&verified), exact_expiry),
            Some(OfflineAnswer {
                value,
                staleness: Staleness::Stale { age_ms: ttl_ms },
            })
        );

        // Extreme timestamp u64::MAX must classify as Stale without overflow.
        let at_max = offline_answer(Some(&verified), u64::MAX);
        prop_assert!(
            matches!(
                at_max,
                Some(OfflineAnswer {
                    staleness: Staleness::Stale { .. },
                    ..
                })
            ),
            "expected OfflineAnswer with Stale staleness"
        );
    }

    #[test]
    fn signed_snapshot_admits_strictly_newer_generations_and_refuses_rollbacks(
        key_seed in any::<[u8; 32]>(),
        registry in "[a-z0-9._-]{1,24}",
        gen1 in 0u64..10_000,
        delta in 1u64..1_000,
        bindings1 in arb_bindings(),
        bindings2 in arb_bindings(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert_eq!(holder.held(), None);

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings1,
        };
        let Ok(signed1) = snap1.sign(&key) else {
            return Err(TestCaseError::fail("sign snap1 failed"));
        };
        let Ok(admitted1) = holder.admit(&signed1.digest, &signed1) else {
            return Err(TestCaseError::fail("admit snap1 failed"));
        };
        prop_assert_eq!(admitted1, &snap1);

        // Same generation must be refused with NotNewer, leaving held() unchanged.
        prop_assert_eq!(holder.admit(&signed1.digest, &signed1), Err(SnapshotError::NotNewer));
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Strictly newer generation must succeed.
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1.saturating_add(delta),
            bindings: bindings2,
        };
        let Ok(signed2) = snap2.sign(&key) else {
            return Err(TestCaseError::fail("sign snap2 failed"));
        };
        let Ok(admitted2) = holder.admit(&signed2.digest, &signed2) else {
            return Err(TestCaseError::fail("admit snap2 failed"));
        };
        prop_assert_eq!(admitted2, &snap2);
        prop_assert_eq!(holder.held(), Some(&snap2));
    }

    #[test]
    fn snapshot_holder_rejects_digest_signature_and_wrong_registry_tampering(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        registry in "[a-z0-9]{1,16}",
        generation in 1u64..1_000,
        bindings in arb_bindings(),
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        let snap = NamespaceSnapshot {
            registry: registry.clone(),
            generation,
            bindings: bindings.clone(),
        };
        let Ok(signed) = snap.sign(&key) else {
            return Err(TestCaseError::fail("sign failed"));
        };

        // 1. Expected digest mismatch -> DigestMismatch.
        let mut bad_expected = signed.digest;
        bad_expected[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&bad_expected, &signed),
            Err(SnapshotError::DigestMismatch)
        );

        // 2. Signature bit flip -> BadSignature.
        let mut bad_sig = signed.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        // 3. Signed by untrusted key -> BadSignature.
        let Ok(wrong_key_signed) = snap.sign(&other_key) else {
            return Err(TestCaseError::fail("sign with other_key failed"));
        };
        prop_assert_eq!(
            holder.admit(&wrong_key_signed.digest, &wrong_key_signed),
            Err(SnapshotError::BadSignature)
        );

        // 4. Valid signature for a different registry -> WrongRegistry.
        let other_reg_snap = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation,
            bindings,
        };
        let Ok(other_reg_signed) = other_reg_snap.sign(&key) else {
            return Err(TestCaseError::fail("sign other_reg_snap failed"));
        };
        prop_assert_eq!(
            holder.admit(&other_reg_signed.digest, &other_reg_signed),
            Err(SnapshotError::WrongRegistry)
        );

        prop_assert_eq!(holder.held(), None);
    }
}
