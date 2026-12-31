//! Property-based integration tests for `id_sync::namespace_refresh` (Run 87, Refs #4406, #22006).
//!
//! Covers:
//! - Jittered refresh scheduling determinism, boundary saturation (`ttl_ms <= 1`,
//!   `granted_at == u64::MAX`), and ±20% jitter band around 75% of lease TTL.
//! - `Singleflight` leader/waiter state machine, arrival-order release, key isolation,
//!   and re-entry after landing.
//! - `offline_answer` staleness badge transitions, exact lease boundary, and clock-skew
//!   saturation (`now < verified_at`).
//! - `NamespaceSnapshot` / `SnapshotHolder` admission monotonicity, full error precedence
//!   (`TooLarge`, `DigestMismatch`, `BadSignature`, `Malformed`, `WrongRegistry`, `NotNewer`),
//!   and state preservation on refusal.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE,
    SNAPSHOT_VERSION, SignedSnapshot, Singleflight, SnapshotError, SnapshotHolder, Staleness,
    Verified, offline_answer, refresh_at,
};
use proptest::prelude::*;

const SNAPSHOT_SIGNING_CONTEXT: &[u8] = b"id-sync/namespace-snapshot/v1\0";

fn snapshot_strategy() -> impl Strategy<Value = NamespaceSnapshot> {
    (
        "[a-z0-9_-]{1,16}",
        any::<u64>(),
        prop::collection::btree_map(
            "[a-z0-9_.-]{1,16}",
            prop::collection::vec(any::<u8>(), 0..32),
            0..8,
        ),
    )
        .prop_map(|(registry, generation, bindings)| NamespaceSnapshot {
            registry,
            generation,
            bindings,
        })
}

fn sign_raw_blob(blob: Vec<u8>, key: &SigningKey) -> SignedSnapshot {
    let digest = *blake3::hash(&blob).as_bytes();
    let mut message = SNAPSHOT_SIGNING_CONTEXT.to_vec();
    message.extend_from_slice(&digest);
    let signature = key.sign(&message).to_bytes();
    SignedSnapshot {
        blob,
        digest,
        signature,
    }
}

proptest! {
    #[test]
    fn refresh_at_boundary_saturation_and_jitter_band(
        granted_at in any::<u64>(),
        ttl_ms in any::<u64>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..48),
    ) {
        let first = refresh_at(granted_at, ttl_ms, &requester, &name);
        let second = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(first, second, "refresh_at must be deterministic");
        prop_assert!(first >= granted_at, "refresh_at must never precede granted_at");

        if ttl_ms <= 1 {
            prop_assert_eq!(first, granted_at);
        } else if let Some(expiry) = granted_at.checked_add(ttl_ms) {
            prop_assert!(first < expiry, "refresh_at must strictly precede expiry");
            let delay = u128::from(first - granted_at);
            let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
            let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
            let latest = u128::from(ttl_ms - 1);
            let low = centre.saturating_sub(spread).min(latest);
            let high = (centre + spread).min(latest);
            prop_assert!(delay >= low && delay <= high);
        } else {
            prop_assert!(first <= granted_at.saturating_add(ttl_ms));
        }
    }

    #[test]
    fn singleflight_waiter_order_isolation_and_reentry(
        ops in prop::collection::vec((0u8..6, any::<bool>()), 1..64),
    ) {
        let mut sf: Singleflight<u8> = Singleflight::new();
        let mut model: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        let mut last_waiter: Option<u64> = None;

        for (key, is_join) in ops {
            if is_join {
                let flight = sf.join(&key);
                if let Some(waiters) = model.get_mut(&key) {
                    match flight {
                        Flight::Wait(id) => {
                            if let Some(prev) = last_waiter {
                                prop_assert!(id > prev, "waiter ids must strictly increase");
                            }
                            last_waiter = Some(id);
                            waiters.push(id);
                        }
                        Flight::Lead => {
                            return Err(TestCaseError::fail("expected Wait for in-flight key"));
                        }
                    }
                } else {
                    prop_assert_eq!(flight, Flight::Lead);
                    model.insert(key, Vec::new());
                }
            } else {
                let released = sf.land(&key);
                let expected = model.remove(&key).unwrap_or_default();
                prop_assert_eq!(released, expected);
            }

            prop_assert_eq!(sf.len(), model.len());
            prop_assert_eq!(sf.is_empty(), model.is_empty());
            for probe in 0u8..6 {
                prop_assert_eq!(sf.in_flight(&probe), model.contains_key(&probe));
            }
        }
    }

    #[test]
    fn offline_answer_staleness_boundary_and_clock_skew(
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
        let Some(answer) = offline_answer(Some(&verified), now) else {
            return Err(TestCaseError::fail("Some(verified) must produce Some(OfflineAnswer)"));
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
    fn signed_snapshot_admit_monotonicity_and_refusal_isolation(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        mut base in snapshot_strategy(),
        gen_delta in 1u64..1_000_000,
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);

        // Keep generation below u64::MAX - gen_delta so gen2 > gen1 cleanly.
        base.generation %= u64::MAX - gen_delta;
        let mut holder = SnapshotHolder::new(base.registry.clone(), key.verifying_key());
        prop_assert_eq!(holder.held(), None);

        let Ok(signed1) = base.sign(&key) else {
            return Err(TestCaseError::fail("valid snapshot must sign"));
        };

        // Digest mismatch must fail before signature and preserve held() == None.
        let mut bad_expected = signed1.digest;
        bad_expected[0] ^= 0xff;
        prop_assert_eq!(
            holder.admit(&bad_expected, &signed1),
            Err(SnapshotError::DigestMismatch)
        );
        prop_assert_eq!(holder.held(), None);

        // Foreign signing key must fail with BadSignature.
        let Ok(forged) = base.sign(&other) else {
            return Err(TestCaseError::fail("forged snapshot must sign under other key"));
        };
        prop_assert_eq!(
            holder.admit(&forged.digest, &forged),
            Err(SnapshotError::BadSignature)
        );
        prop_assert_eq!(holder.held(), None);

        // Wrong registry must fail with WrongRegistry.
        let mut foreign_reg = base.clone();
        foreign_reg.registry.push_str("-other");
        let Ok(foreign_signed) = foreign_reg.sign(&key) else {
            return Err(TestCaseError::fail("foreign registry snapshot must sign"));
        };
        prop_assert_eq!(
            holder.admit(&foreign_signed.digest, &foreign_signed),
            Err(SnapshotError::WrongRegistry)
        );
        prop_assert_eq!(holder.held(), None);

        // Valid admission succeeds.
        let Ok(admitted1) = holder.admit(&signed1.digest, &signed1) else {
            return Err(TestCaseError::fail("valid signed snapshot must admit"));
        };
        prop_assert_eq!(admitted1, &base);
        prop_assert_eq!(holder.held(), Some(&base));

        // Same generation must be refused with NotNewer and keep held unchanged.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&base));

        // Strictly higher generation advances held state.
        let mut next = base.clone();
        next.generation = base.generation + gen_delta;
        let Ok(signed2) = next.sign(&key) else {
            return Err(TestCaseError::fail("next generation snapshot must sign"));
        };
        let Ok(admitted2) = holder.admit(&signed2.digest, &signed2) else {
            return Err(TestCaseError::fail("higher generation snapshot must admit"));
        };
        prop_assert_eq!(admitted2.generation, next.generation);

        // Rollback to base generation must fail with NotNewer and preserve next.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );
        prop_assert_eq!(holder.held(), Some(&next));
    }

    #[test]
    fn signed_malformed_cbor_snapshots_are_refused(
        key_seed in any::<[u8; 32]>(),
        registry in "[a-z0-9_-]{1,12}",
        bad_version in 2u64..100,
        generation in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut holder = SnapshotHolder::new(registry.clone(), key.verifying_key());

        // 1. Wrong version number signed by the genuine registry key.
        let wrong_ver = Value::Array(vec![
            Value::UInt(bad_version),
            Value::Text(registry.clone()),
            Value::UInt(generation),
            Value::Array(Vec::new()),
        ]);
        let Ok(wrong_ver_blob) = encode_canonical(&wrong_ver) else {
            return Err(TestCaseError::fail("encode_canonical should succeed"));
        };
        let wrong_ver_signed = sign_raw_blob(wrong_ver_blob, &key);
        prop_assert_eq!(
            holder.admit(&wrong_ver_signed.digest, &wrong_ver_signed),
            Err(SnapshotError::Malformed)
        );

        // 2. Unsorted binding keys signed by the genuine registry key.
        let unsorted = Value::Array(vec![
            Value::UInt(SNAPSHOT_VERSION),
            Value::Text(registry),
            Value::UInt(generation),
            Value::Array(vec![
                Value::Array(vec![Value::Text("zeta".to_owned()), Value::Bytes(vec![1])]),
                Value::Array(vec![Value::Text("alpha".to_owned()), Value::Bytes(vec![2])]),
            ]),
        ]);
        let Ok(unsorted_blob) = encode_canonical(&unsorted) else {
            return Err(TestCaseError::fail("encode_canonical should succeed"));
        };
        let unsorted_signed = sign_raw_blob(unsorted_blob, &key);
        prop_assert_eq!(
            holder.admit(&unsorted_signed.digest, &unsorted_signed),
            Err(SnapshotError::Malformed)
        );
        prop_assert_eq!(holder.held(), None);
    }
}

#[test]
fn snapshot_error_display_messages_are_distinct_and_too_large_takes_precedence() {
    let variants = [
        SnapshotError::TooLarge,
        SnapshotError::DigestMismatch,
        SnapshotError::BadSignature,
        SnapshotError::Malformed,
        SnapshotError::WrongRegistry,
        SnapshotError::NotNewer,
    ];
    let messages: BTreeSet<String> = variants.iter().map(ToString::to_string).collect();
    assert_eq!(messages.len(), variants.len());
    assert!(messages.iter().all(|msg| !msg.is_empty()));

    let key = SigningKey::from_bytes(&[9u8; 32]);
    let mut holder = SnapshotHolder::new("atlas".to_owned(), key.verifying_key());
    let oversized = SignedSnapshot {
        blob: vec![0u8; MAX_SNAPSHOT_BYTES + 1],
        digest: [0u8; 32],
        signature: [0u8; 64],
    };
    assert_eq!(
        holder.admit(&[1u8; 32], &oversized),
        Err(SnapshotError::TooLarge)
    );
    assert_eq!(holder.held(), None);
}
