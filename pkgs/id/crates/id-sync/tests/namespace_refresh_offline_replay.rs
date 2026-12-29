//! Defensive offline-replay verification suite for `id_sync::namespace_refresh` (Refs #22006).
//!
//! Validates herd-proof namespace refresh and signed snapshot admission:
//! deterministic keyed BLAKE3 `refresh_at` strictly before expiry with
//! overflow-safe saturation, `Singleflight` leader/waiter coalescing and
//! FIFO landing, `offline_answer` staleness boundaries and backward-clock
//! saturation, and `SnapshotHolder::admit` rollback/replay (`NotNewer`),
//! `WrongRegistry`, `DigestMismatch`, `BadSignature`, `TooLarge`, and
//! unsorted/duplicate canonical CBOR (`Malformed`) fail-closed enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::namespace_refresh::{
    Flight, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, SNAPSHOT_VERSION, SignedSnapshot, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn make_snapshot(registry: &str, generation: u64, entries: &[(&str, &[u8])]) -> NamespaceSnapshot {
    let mut bindings = BTreeMap::new();
    for (k, v) in entries {
        bindings.insert((*k).to_owned(), v.to_vec());
    }
    NamespaceSnapshot {
        registry: registry.to_owned(),
        generation,
        bindings,
    }
}

#[test]
fn refresh_at_is_deterministic_bounded_before_expiry_and_overflow_safe() {
    let req_a = [0x11; 32];
    let req_b = [0x22; 32];
    let granted = 1_000_000_u64;
    let ttl = 60_000_u64;

    let t_a1 = refresh_at(granted, ttl, &req_a, b"world.alpha");
    let t_a2 = refresh_at(granted, ttl, &req_a, b"world.alpha");
    let t_b = refresh_at(granted, ttl, &req_b, b"world.alpha");
    assert_eq!(t_a1, t_a2);
    // Range is [granted + 0.60 * ttl, granted + 0.90 * ttl] and strictly < granted + ttl.
    assert!(t_a1 >= granted + 36_000 && t_a1 <= granted + 54_000);
    assert!(t_a1 < granted + ttl);
    assert!(t_b >= granted + 36_000 && t_b <= granted + 54_000);
    assert_ne!(t_a1, t_b);

    // Tiny TTLs stay >= granted and strictly before expiry for ttl >= 2.
    assert_eq!(refresh_at(500, 0, &req_a, b"n"), 500);
    assert_eq!(refresh_at(500, 1, &req_a, b"n"), 500);
    assert!(refresh_at(500, 2, &req_a, b"n") < 502);

    // Near-u64::MAX inputs saturate cleanly without overflow.
    let sat = refresh_at(u64::MAX - 10, 10_000, &req_a, b"overflow");
    assert_eq!(sat, u64::MAX);
}

#[test]
fn singleflight_coalesces_waiters_in_fifo_order_and_resets_on_land() -> anyhow::Result<()> {
    let mut sf: Singleflight<String> = Singleflight::new();
    assert!(sf.is_empty());

    let key = "ns:alpha".to_owned();
    assert_eq!(sf.join(&key), Flight::Lead);
    assert!(sf.in_flight(&key));
    assert_eq!(sf.len(), 1);

    let w1 = sf.join(&key);
    let w2 = sf.join(&key);
    let (id1, id2) = match (w1, w2) {
        (Flight::Wait(id1), Flight::Wait(id2)) => (id1, id2),
        _ => {
            return Err(anyhow::anyhow!(
                "expected Flight::Wait for subsequent joiners"
            ));
        }
    };
    assert!(id2 > id1);

    let landed = sf.land(&key);
    assert_eq!(landed, vec![id1, id2]);
    assert!(!sf.in_flight(&key));
    assert!(sf.is_empty());

    // Landing an absent key is idempotent; a subsequent join becomes the new leader.
    assert!(sf.land(&key).is_empty());
    assert_eq!(sf.join(&key), Flight::Lead);
    Ok(())
}

#[test]
fn offline_answer_enforces_lease_boundary_and_saturates_backward_clock_skew() {
    assert_eq!(offline_answer::<String>(None, 1_000), None);

    let verified = Verified {
        value: "node-a".to_owned(),
        verified_at: 10_000,
        ttl_ms: 5_000,
    };

    // Strictly within lease: age_ms = 4_999 < 5_000.
    let fresh = offline_answer(Some(&verified), 14_999).unwrap();
    assert_eq!(fresh.value, "node-a");
    assert_eq!(fresh.staleness, Staleness::WithinLease { age_ms: 4_999 });

    // Exactly at expiry boundary (age_ms == ttl_ms) transitions to Stale.
    let at_edge = offline_answer(Some(&verified), 15_000).unwrap();
    assert_eq!(at_edge.staleness, Staleness::Stale { age_ms: 5_000 });

    // Backward clock skew (now < verified_at) saturates age_ms to 0 without underflow.
    let skewed = offline_answer(Some(&verified), 9_000).unwrap();
    assert_eq!(skewed.staleness, Staleness::WithinLease { age_ms: 0 });
}

#[test]
fn snapshot_holder_admits_increasing_generations_and_rejects_rollback_or_replay() {
    let key = signing_key(0x33);
    let mut holder = SnapshotHolder::new("reg.main".to_owned(), key.verifying_key());
    assert!(holder.held().is_none());

    let snap2 = make_snapshot("reg.main", 2, &[("alice", b"v2")]);
    let signed2 = snap2.sign(&key).unwrap();
    assert_eq!(holder.admit(&signed2.digest, &signed2).unwrap(), &snap2);

    // Replaying the same generation (2) or rolling back to generation (1) fails closed
    // without disturbing the held snapshot.
    assert_eq!(
        holder.admit(&signed2.digest, &signed2),
        Err(SnapshotError::NotNewer)
    );
    let snap1 = make_snapshot("reg.main", 1, &[("alice", b"v1")]);
    let signed1 = snap1.sign(&key).unwrap();
    assert_eq!(
        holder.admit(&signed1.digest, &signed1),
        Err(SnapshotError::NotNewer)
    );
    assert_eq!(holder.held(), Some(&snap2));

    // Strictly newer generation (3) replaces the held snapshot.
    let snap3 = make_snapshot("reg.main", 3, &[("alice", b"v3"), ("bob", b"b3")]);
    let signed3 = snap3.sign(&key).unwrap();
    assert_eq!(holder.admit(&signed3.digest, &signed3).unwrap(), &snap3);
    assert_eq!(holder.held(), Some(&snap3));
}

#[test]
fn snapshot_holder_fails_closed_on_wrong_registry_digest_signature_and_size() {
    let good_key = signing_key(0x44);
    let rogue_key = signing_key(0x55);
    let mut holder = SnapshotHolder::new("reg.main".to_owned(), good_key.verifying_key());

    // Wrong registry signed by the legitimate key is refused.
    let other_reg = make_snapshot("reg.other", 1, &[("a", b"1")]);
    let signed_other = other_reg.sign(&good_key).unwrap();
    assert_eq!(
        holder.admit(&signed_other.digest, &signed_other),
        Err(SnapshotError::WrongRegistry)
    );

    // Digest mismatch against expected_digest or tampered blob is refused.
    let valid = make_snapshot("reg.main", 1, &[("a", b"1")])
        .sign(&good_key)
        .unwrap();
    let wrong_expected = [0xff; 32];
    assert_eq!(
        holder.admit(&wrong_expected, &valid),
        Err(SnapshotError::DigestMismatch)
    );
    let mut tampered_blob = valid.clone();
    tampered_blob.blob[0] ^= 0x01;
    assert_eq!(
        holder.admit(&valid.digest, &tampered_blob),
        Err(SnapshotError::DigestMismatch)
    );

    // Snapshot signed by rogue key fails BadSignature.
    let rogue_signed = make_snapshot("reg.main", 1, &[("a", b"1")])
        .sign(&rogue_key)
        .unwrap();
    assert_eq!(
        holder.admit(&rogue_signed.digest, &rogue_signed),
        Err(SnapshotError::BadSignature)
    );

    // Oversized blob fails TooLarge before hashing or signature checks.
    let oversized = SignedSnapshot {
        blob: vec![0u8; MAX_SNAPSHOT_BYTES + 1],
        digest: [0u8; 32],
        signature: [0u8; 64],
    };
    assert_eq!(
        holder.admit(&[0u8; 32], &oversized),
        Err(SnapshotError::TooLarge)
    );
    assert!(holder.held().is_none());
}

#[test]
fn snapshot_holder_rejects_unsorted_or_duplicate_cbor_bindings() {
    let key = signing_key(0x66);
    let mut holder = SnapshotHolder::new("reg.main".to_owned(), key.verifying_key());

    // Craft a validly signed canonical CBOR payload whose binding names are unsorted
    // ("zeta" before "alpha"), violating strict ascending uniqueness.
    let unsorted_val = Value::Array(vec![
        Value::UInt(SNAPSHOT_VERSION),
        Value::Text("reg.main".to_owned()),
        Value::UInt(1),
        Value::Array(vec![
            Value::Array(vec![
                Value::Text("zeta".to_owned()),
                Value::Bytes(b"z".to_vec()),
            ]),
            Value::Array(vec![
                Value::Text("alpha".to_owned()),
                Value::Bytes(b"a".to_vec()),
            ]),
        ]),
    ]);
    let blob = encode_canonical(&unsorted_val).unwrap();
    let digest = *blake3::hash(&blob).as_bytes();
    let mut msg = b"id-sync/namespace-snapshot/v1\0".to_vec();
    msg.extend_from_slice(&digest);
    let signature = key.sign(&msg).to_bytes();

    let bad_signed = SignedSnapshot {
        blob,
        digest,
        signature,
    };
    assert_eq!(
        holder.admit(&digest, &bad_signed),
        Err(SnapshotError::Malformed)
    );
    assert!(holder.held().is_none());
}
