#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{AdCache, TransportAdvertisement};

#[test]
fn cache_enforces_strictly_increasing_sequence_and_tracks_expiry() {
    let key = SigningKey::from_bytes(&[19u8; 32]);
    let attacker = SigningKey::from_bytes(&[20u8; 32]);
    let subject = TransportAdvertisement::subject_for(&key.verifying_key());
    let now = 1_700_000_000;

    let mut cache = AdCache::new();
    assert_eq!(cache.cached_sequence(), 0);
    assert!(cache.current(now).is_none());

    let ad4 = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: now,
        expires_at: now + 300,
        sequence: 4,
    }
    .sign(&key);
    assert!(cache.accept(ad4.clone(), &subject));
    assert_eq!(cache.cached_sequence(), 4);
    assert!(!cache.current(now + 299).unwrap().degraded);
    assert!(cache.current(now + 300).unwrap().degraded);

    // Equal and older sequences rejected.
    assert!(!cache.accept(ad4, &subject));
    let ad2 = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: now,
        expires_at: now + 600,
        sequence: 2,
    }
    .sign(&key);
    assert!(!cache.accept(ad2, &subject));

    // Forged higher sequence rejected.
    let forged = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: now,
        expires_at: now + 600,
        sequence: 99,
    }
    .sign(&attacker);
    assert!(!cache.accept(forged, &subject));
    assert_eq!(cache.cached_sequence(), 4);

    // Valid higher sequence upgrades cache.
    let ad5 = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: now + 100,
        expires_at: now + 700,
        sequence: 5,
    }
    .sign(&key);
    assert!(cache.accept(ad5, &subject));
    assert_eq!(cache.cached_sequence(), 5);
}
