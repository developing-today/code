#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{TransportAdvertisement, select_freshest};

fn signed_ad(
    key: &SigningKey,
    subject: &str,
    seq: u64,
    issued_at: u64,
    ttl: u64,
) -> id_core::transport_advertisement::SignedAdvertisement {
    TransportAdvertisement {
        subject: subject.to_string(),
        transports: vec![],
        issued_at,
        expires_at: issued_at + ttl,
        sequence: seq,
    }
    .sign(key)
}

#[test]
fn select_freshest_prefers_fresh_highest_seq_and_falls_back_to_highest_expired() {
    let key = SigningKey::from_bytes(&[14u8; 32]);
    let attacker = SigningKey::from_bytes(&[15u8; 32]);
    let subject = TransportAdvertisement::subject_for(&key.verifying_key());
    let now = 1_700_000_000;

    assert!(select_freshest(&[], &subject, now).is_none());

    let forged = signed_ad(&attacker, &subject, 999, now, 3600);
    let exp_high = signed_ad(&key, &subject, 50, now - 7200, 3600);
    let exp_low = signed_ad(&key, &subject, 20, now - 7200, 3600);
    let fresh_low = signed_ad(&key, &subject, 5, now, 3600);
    let fresh_high = signed_ad(&key, &subject, 12, now, 3600);

    // Fresh beats expired regardless of sequence, ignoring forged.
    let ads_mixed = [forged.clone(), exp_high.clone(), fresh_low, fresh_high];
    let sel = select_freshest(&ads_mixed, &subject, now).unwrap();
    assert!(!sel.degraded);
    assert_eq!(sel.advertisement.sequence, 12);

    // Only expired + forged -> highest expired wins, degraded.
    let ads_lkg = [forged, exp_low, exp_high];
    let lkg = select_freshest(&ads_lkg, &subject, now).unwrap();
    assert!(lkg.degraded);
    assert_eq!(lkg.advertisement.sequence, 50);
}
