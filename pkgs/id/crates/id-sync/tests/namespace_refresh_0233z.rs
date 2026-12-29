//! Integration tests for `id_sync::namespace_refresh` covering deterministic
//! jittered refresh bounds, `Singleflight` deduplication, offline staleness
//! badges, and `SignedSnapshot` / `SnapshotHolder` verification invariants.
//!
//! Refs #22006.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, MAX_SNAPSHOT_BYTES, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE,
    Singleflight, SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};

#[test]
fn refresh_at_stays_within_jitter_band_and_strictly_before_expiry() {
    assert_eq!(REFRESH_CENTRE_PER_MILLE, 750);
    assert_eq!(JITTER_PER_MILLE, 200);

    let granted_at = 10_000_u64;
    let ttl_ms = 100_000_u64;
    // 75% +/- 20% of 75% => [60_000, 90_000] offset.
    let min_expected = granted_at + 60_000;
    let max_expected = granted_at + 90_000;

    let mut distinct = std::collections::BTreeSet::new();
    for i in 0_u8..32 {
        let requester = [i; 32];
        let t1 = refresh_at(granted_at, ttl_ms, &requester, b"alpha.id");
        let t2 = refresh_at(granted_at, ttl_ms, &requester, b"alpha.id");
        assert_eq!(t1, t2);
        assert!(t1 >= min_expected && t1 <= max_expected);
        assert!(t1 < granted_at + ttl_ms);
        distinct.insert(t1);
    }
    assert!(distinct.len() > 1);

    // Short lease (2 ms) still refreshes strictly before expiry and never before grant.
    let short = refresh_at(500, 2, &[1_u8; 32], b"short.id");
    assert!(short >= 500 && short < 502);

    // Zero TTL clamps to granted_at without underflow.
    assert_eq!(refresh_at(500, 0, &[1_u8; 32], b"zero.id"), 500);
}

#[test]
fn singleflight_deduplicates_waiters_and_releases_in_fifo_order() {
    let mut sf = Singleflight::<String>::new();
    assert!(sf.is_empty());
    assert_eq!(sf.len(), 0);

    let key = "registry.example".to_owned();
    assert_eq!(sf.join(&key), Flight::Lead);
    assert!(sf.in_flight(&key));
    assert_eq!(sf.len(), 1);

    let w0 = sf.join(&key);
    let w1 = sf.join(&key);
    assert_eq!(w0, Flight::Wait(0));
    assert_eq!(w1, Flight::Wait(1));

    // Landing releases waiters in arrival order and clears the flight.
    assert_eq!(sf.land(&key), vec![0, 1]);
    assert!(!sf.in_flight(&key));
    assert!(sf.is_empty());

    // Landing a non-existent key is a no-op returning empty.
    assert!(sf.land(&key).is_empty());

    // A subsequent join starts a new Lead flight.
    assert_eq!(sf.join(&key), Flight::Lead);
}

#[test]
fn offline_answer_badges_fresh_boundary_and_stale_readings() {
    assert_eq!(offline_answer::<String>(None, 1_000), None);

    let verified = Verified {
        value: "node-abc".to_owned(),
        verified_at: 1_000,
        ttl_ms: 5_000,
    };

    // Before verified_at saturates age to 0 (WithinLease).
    let early = offline_answer(Some(&verified), 900);
    assert_eq!(
        early.map(|a| a.staleness),
        Some(Staleness::WithinLease { age_ms: 0 })
    );

    // 1 ms before lease end is still WithinLease.
    let almost = offline_answer(Some(&verified), 5_999);
    assert_eq!(
        almost.map(|a| a.staleness),
        Some(Staleness::WithinLease { age_ms: 4_999 })
    );

    // Exact expiry boundary (age == ttl_ms) transitions to Stale.
    let boundary = offline_answer(Some(&verified), 6_000);
    assert_eq!(
        boundary.map(|a| a.staleness),
        Some(Staleness::Stale { age_ms: 5_000 })
    );
}

#[test]
fn snapshot_holder_admits_monotonic_signed_snapshots_and_rejects_tampering(
) -> Result<(), Box<dyn std::error::Error>> {
    let key = SigningKey::from_bytes(&[11_u8; 32]);
    let other_key = SigningKey::from_bytes(&[22_u8; 32]);
    let mut holder = SnapshotHolder::new("main-registry".to_owned(), key.verifying_key());
    assert!(holder.held().is_none());

    let mut bindings = BTreeMap::new();
    bindings.insert("alice".to_owned(), b"key-alice-v1".to_vec());
    let snap1 = NamespaceSnapshot {
        registry: "main-registry".to_owned(),
        generation: 1,
        bindings,
    };
    let signed1 = snap1.sign(&key)?;

    // Wrong expected digest is refused without mutating holder.
    let bad_digest = [0xFF_u8; 32];
    assert_eq!(
        holder.admit(&bad_digest, &signed1),
        Err(SnapshotError::DigestMismatch)
    );
    assert!(holder.held().is_none());

    // Wrong signing key is refused with BadSignature.
    let wrong_sig = snap1.sign(&other_key)?;
    assert_eq!(
        holder.admit(&wrong_sig.digest, &wrong_sig),
        Err(SnapshotError::BadSignature)
    );
    assert!(holder.held().is_none());

    // Wrong registry signed by trusted key is refused with WrongRegistry.
    let wrong_reg = NamespaceSnapshot {
        registry: "other-registry".to_owned(),
        generation: 1,
        bindings: BTreeMap::new(),
    };
    let signed_wrong_reg = wrong_reg.sign(&key)?;
    assert_eq!(
        holder.admit(&signed_wrong_reg.digest, &signed_wrong_reg),
        Err(SnapshotError::WrongRegistry)
    );

    // Valid generation 1 snapshot is admitted.
    let admitted = holder.admit(&signed1.digest, &signed1)?;
    assert_eq!(admitted.generation, 1);
    assert_eq!(holder.held(), Some(&snap1));

    // Replaying same generation fails with NotNewer and preserves held snapshot.
    assert_eq!(
        holder.admit(&signed1.digest, &signed1),
        Err(SnapshotError::NotNewer)
    );

    // Oversized blob fails closed with TooLarge before signature or CBOR work.
    let mut oversized = signed1.clone();
    oversized.blob = vec![0_u8; MAX_SNAPSHOT_BYTES + 1];
    assert_eq!(
        holder.admit(&oversized.digest, &oversized),
        Err(SnapshotError::TooLarge)
    );

    // Generation 2 replaces generation 1 cleanly.
    let mut bindings2 = BTreeMap::new();
    bindings2.insert("alice".to_owned(), b"key-alice-v2".to_vec());
    bindings2.insert("bob".to_owned(), b"key-bob-v1".to_vec());
    let snap2 = NamespaceSnapshot {
        registry: "main-registry".to_owned(),
        generation: 2,
        bindings: bindings2,
    };
    let signed2 = snap2.sign(&key)?;
    let admitted2 = holder.admit(&signed2.digest, &signed2)?;
    assert_eq!(admitted2.generation, 2);
    assert_eq!(admitted2.bindings.len(), 2);
    Ok(())
}
