//! Property-based tests for `id_sync::namespace_refresh`:
//! `refresh_at` deterministic jitter bounds and overflow safety, `Singleflight`
//! leader/waiter FIFO lifecycle, `offline_answer` lease-staleness boundaries,
//! and `SnapshotHolder` monotonic admission and error-path atomicity.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE,
    SNAPSHOT_VERSION, Singleflight, SnapshotError, SnapshotHolder, Staleness, Verified,
    offline_answer, refresh_at,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn refresh_at_is_deterministic_bounded_and_overflow_safe(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assert_eq!(REFRESH_CENTRE_PER_MILLE, 750);
        prop_assert_eq!(JITTER_PER_MILLE, 200);

        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second);
        prop_assert!(first >= granted_at);

        if let Some(expiry) = granted_at.checked_add(ttl_ms) {
            if ttl_ms >= 2 {
                prop_assert!(first < expiry);
            } else {
                prop_assert!(first <= expiry);
            }
        }
    }

    #[test]
    fn singleflight_leads_once_preserves_waiter_fifo_and_resets_on_land(
        ops in prop::collection::vec((0_u8..=5_u8, any::<bool>()), 1..=48),
    ) {
        let mut sf: Singleflight<u8> = Singleflight::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        prop_assert!(sf.is_empty());

        for (key, is_join) in ops {
            if is_join {
                let flight = sf.join(&key);
                if let Some(waiters) = model.get_mut(&key) {
                    match flight {
                        Flight::Wait(id) => {
                            if let Some(&prev) = waiters.last() {
                                prop_assert!(id > prev);
                            }
                            waiters.push(id);
                        }
                        Flight::Lead => {
                            return Err(TestCaseError::fail(
                                "expected Flight::Wait while key is already in flight",
                            ));
                        }
                    }
                } else {
                    prop_assert_eq!(flight, Flight::Lead);
                    model.insert(key, Vec::new());
                }
            } else {
                let landed = sf.land(&key);
                let expected = model.remove(&key).unwrap_or_default();
                prop_assert_eq!(landed, expected);
            }

            prop_assert_eq!(sf.in_flight(&key), model.contains_key(&key));
            prop_assert_eq!(sf.len(), model.len());
            prop_assert_eq!(sf.is_empty(), model.is_empty());
        }
    }

    #[test]
    fn offline_answer_respects_none_and_lease_staleness_boundary(
        value in prop::collection::vec(any::<u8>(), 0..=32),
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
        let Some(answer) = offline_answer(Some(&verified), now) else {
            return Err(TestCaseError::fail("expected Some(OfflineAnswer)"));
        };
        prop_assert_eq!(answer.value, value);

        let expected_age = now.saturating_sub(verified_at);
        if expected_age < ttl_ms {
            prop_assert_eq!(
                answer.staleness,
                Staleness::WithinLease {
                    age_ms: expected_age
                }
            );
        } else {
            prop_assert_eq!(
                answer.staleness,
                Staleness::Stale {
                    age_ms: expected_age
                }
            );
        }
    }

    #[test]
    fn snapshot_holder_admits_monotonic_generations_and_rejects_faults_atomically(
        key_seed in 1_u8..=240_u8,
        wrong_key_delta in 1_u8..=10_u8,
        registry in "[a-z][a-z0-9.-]{1,16}",
        gen1 in 1_u64..=10_000_u64,
        gen_delta in 1_u64..=10_000_u64,
        bindings in prop::collection::btree_map("[a-z]{1,8}", prop::collection::vec(any::<u8>(), 0..=16), 0..=6),
    ) {
        prop_assert_eq!(SNAPSHOT_VERSION, 1);
        prop_assert!(MAX_SNAPSHOT_BYTES >= 1024);

        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let wrong_key = SigningKey::from_bytes(&[key_seed.wrapping_add(wrong_key_delta); 32]);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());
        prop_assert_eq!(holder.held(), None);

        let snap1 = NamespaceSnapshot {
            registry: registry.clone(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let signed1 = match snap1.sign(&key) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign snap1 failed: {err}"))),
        };

        // Digest mismatch on expected_digest must fail and leave held() unchanged.
        let mut bad_digest = signed1.digest;
        bad_digest[0] ^= 0x01;
        prop_assert_eq!(
            holder.admit(&bad_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert_eq!(holder.held(), None);

        // Wrong signing key must fail with BadSignature and leave held() unchanged.
        let signed_wrong_key = match snap1.sign(&wrong_key) {
            Ok(s) => s,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "sign with wrong_key failed: {err}"
                )));
            }
        };
        prop_assert_eq!(
            holder.admit(&signed_wrong_key.digest, &signed_wrong_key),
            Err(SnapshotError::BadSignature)
        );
        prop_assert_eq!(holder.held(), None);

        // Wrong registry name must fail with WrongRegistry and leave held() unchanged.
        let wrong_reg_snap = NamespaceSnapshot {
            registry: format!("{registry}-other"),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let signed_wrong_reg = match wrong_reg_snap.sign(&key) {
            Ok(s) => s,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "sign wrong_reg_snap failed: {err}"
                )));
            }
        };
        prop_assert_eq!(
            holder.admit(&signed_wrong_reg.digest, &signed_wrong_reg),
            Err(SnapshotError::WrongRegistry)
        );
        prop_assert_eq!(holder.held(), None);

        // Valid snap1 is admitted cleanly.
        let admitted1 = match holder.admit(&signed1.digest, &signed1) {
            Ok(s) => s.clone(),
            Err(err) => return Err(TestCaseError::fail(format!("admit snap1 failed: {err}"))),
        };
        prop_assert_eq!(admitted1, snap1.clone());
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Same or older generation must be refused with NotNewer without mutating held().
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&snap1));

        // Strictly newer generation succeeds and replaces held().
        let snap2 = NamespaceSnapshot {
            registry,
            generation: gen1.saturating_add(gen_delta),
            bindings,
        };
        let signed2 = match snap2.sign(&key) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign snap2 failed: {err}"))),
        };
        let admitted2 = match holder.admit(&signed2.digest, &signed2) {
            Ok(s) => s.clone(),
            Err(err) => return Err(TestCaseError::fail(format!("admit snap2 failed: {err}"))),
        };
        prop_assert_eq!(admitted2, snap2.clone());
        prop_assert_eq!(holder.held(), Some(&snap2));
    }
}
