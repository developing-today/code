//! Property-based tests for `id_sync::namespace_refresh` herd-proof primitives.
//!
//! Covers `refresh_at` jitter bounds and overflow safety, `Singleflight` waiter
//! coalescing, `offline_answer` `WithinLease`/`Staleness` boundary semantics, and
//! `NamespaceSnapshot` / `SnapshotHolder::admit` verification and monotonic
//! generation enforcement (`Refs #4406`, `Refs #25105`).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, NamespaceSnapshot, Singleflight, SnapshotError, SnapshotHolder, Staleness, Verified,
    offline_answer, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn proptest_refresh_at_bounds_and_determinism(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..48),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);

        let expiry = granted_at.saturating_add(ttl_ms);
        prop_assert!(first <= expiry);
        if ttl_ms >= 2 && granted_at.checked_add(ttl_ms).is_some() {
            prop_assert!(first < expiry);
        }
    }

    #[test]
    fn proptest_singleflight_coalesces_waiters_in_arrival_order(
        key in "[a-z0-9_-]{1,24}",
        waiters_n in 0usize..=12usize,
    ) {
        let mut sf: Singleflight<String> = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert!(!sf.in_flight(&key));

        prop_assert_eq!(sf.join(&key), Flight::Lead);
        prop_assert!(sf.in_flight(&key));
        prop_assert_eq!(sf.len(), 1);

        let mut expected = Vec::with_capacity(waiters_n);
        for _ in 0..waiters_n {
            match sf.join(&key) {
                Flight::Wait(id) => {
                    if let Some(&prev) = expected.last() {
                        prop_assert!(id > prev);
                    }
                    expected.push(id);
                }
                Flight::Lead => {
                    return Err(TestCaseError::fail("duplicate Flight::Lead for active key"));
                }
            }
        }

        let landed = sf.land(&key);
        prop_assert_eq!(landed, expected);
        prop_assert!(!sf.in_flight(&key));
        prop_assert!(sf.is_empty());
        prop_assert!(sf.land(&key).is_empty());
    }

    #[test]
    fn proptest_offline_answer_within_lease_vs_stale(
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
        let Some(ans) = offline_answer(Some(&verified), now) else {
            return Err(TestCaseError::fail("expected Some(OfflineAnswer)"));
        };
        prop_assert_eq!(ans.value, value);

        let expected_age = now.saturating_sub(verified_at);
        if expected_age < ttl_ms {
            prop_assert_eq!(ans.staleness, Staleness::WithinLease { age_ms: expected_age });
        } else {
            prop_assert_eq!(ans.staleness, Staleness::Stale { age_ms: expected_age });
        }
    }

    #[test]
    fn proptest_signed_snapshot_admit_and_error_guards(
        key_bytes in any::<[u8; 32]>(),
        other_key_bytes in any::<[u8; 32]>(),
        registry in "[a-z0-9.-]{1,20}",
        gen1 in 1u64..100_000u64,
        gen_delta in 1u64..10_000u64,
        entries in prop::collection::btree_map("[a-z0-9_-]{1,12}", prop::collection::vec(any::<u8>(), 0..24), 0..6),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert!(holder.held().is_none());

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: entries.clone(),
        };
        let signed1 = snap1
            .sign(&key)
            .map_err(|err| TestCaseError::fail(format!("sign snap1 failed: {err}")))?;

        // Mismatched expected digest refused without mutating holder.
        let mut wrong_digest = signed1.digest;
        wrong_digest[0] ^= 0xff;
        prop_assert_eq!(
            holder.admit(&wrong_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert!(holder.held().is_none());

        // Bad signature refused.
        let mut bad_sig = signed1.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&bad_sig.digest, &bad_sig),
            Err(SnapshotError::BadSignature)
        );

        // Valid admit succeeds.
        let admitted = holder
            .admit(&signed1.digest, &signed1)
            .map_err(|err| TestCaseError::fail(format!("admit snap1 failed: {err}")))?;
        prop_assert_eq!(admitted, &snap1);

        // Re-admitting same or older generation fails with NotNewer.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );

        // Wrong registry fails with WrongRegistry.
        let wrong_reg_snap = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation: gen1 + gen_delta,
            bindings: BTreeMap::new(),
        };
        let wrong_reg_signed = wrong_reg_snap
            .sign(&key)
            .map_err(|err| TestCaseError::fail(format!("sign wrong_reg failed: {err}")))?;
        prop_assert_eq!(
            holder.admit(&wrong_reg_signed.digest, &wrong_reg_signed),
            Err(SnapshotError::WrongRegistry)
        );

        // Strictly newer generation succeeds.
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1 + gen_delta,
            bindings: entries,
        };
        let signed2 = snap2
            .sign(&key)
            .map_err(|err| TestCaseError::fail(format!("sign snap2 failed: {err}")))?;
        let admitted2 = holder
            .admit(&signed2.digest, &signed2)
            .map_err(|err| TestCaseError::fail(format!("admit snap2 failed: {err}")))?;
        prop_assert_eq!(admitted2.generation, gen1 + gen_delta);

        // Distinct key cannot sign for this holder.
        if other_key_bytes != key_bytes {
            let other_key = SigningKey::from_bytes(&other_key_bytes);
            let forged = snap2
                .sign(&other_key)
                .map_err(|err| TestCaseError::fail(format!("sign forged failed: {err}")))?;
            prop_assert_eq!(
                holder.admit(&forged.digest, &forged),
                Err(SnapshotError::BadSignature)
            );
        }
    }
}
