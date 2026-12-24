#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{
    AdCache, SignedAdvertisement, Substrate, TransportAdvertisement, resolve, revalidate,
};

struct MemSubstrate(Option<SignedAdvertisement>);
impl Substrate for MemSubstrate {
    fn fetch(&self, _subject: &str) -> Option<SignedAdvertisement> {
        self.0.clone()
    }
}

#[test]
fn resolve_degrades_on_outage_and_revalidate_recovers_fresh_ad() {
    let key = SigningKey::from_bytes(&[23u8; 32]);
    let subject = TransportAdvertisement::subject_for(&key.verifying_key());
    let now = 1_700_000_000;

    let expired = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: now - 7200,
        expires_at: now - 3600,
        sequence: 3,
    }
    .sign(&key);

    let mut cache = AdCache::new();
    assert!(cache.accept(expired, &subject));

    let down = MemSubstrate(None);
    let sel_degraded = resolve(&mut cache, &[&down], &subject, now).unwrap();
    assert!(sel_degraded.degraded);
    assert_eq!(sel_degraded.advertisement.sequence, 3);

    // Background revalidation recovers once a substrate serves a fresher ad.
    let fresh = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: now,
        expires_at: now + 3600,
        sequence: 4,
    }
    .sign(&key);
    let recovered = MemSubstrate(Some(fresh));
    let sel_fresh = revalidate(&mut cache, &[&down, &recovered], &subject, now).unwrap();
    assert!(!sel_fresh.degraded);
    assert_eq!(sel_fresh.advertisement.sequence, 4);
    assert_eq!(cache.cached_sequence(), 4);
}
