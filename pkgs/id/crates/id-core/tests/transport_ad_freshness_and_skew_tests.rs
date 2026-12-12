#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{
    CLOCK_SKEW_SECONDS, TransportAdvertisement, select_freshest,
};

#[test]
fn clock_skew_and_expiry_boundaries_control_degraded_flag() {
    let key = SigningKey::from_bytes(&[13u8; 32]);
    let subject = TransportAdvertisement::subject_for(&key.verifying_key());
    let now = 1_700_000_000;

    // Issued at now + CLOCK_SKEW_SECONDS is still fresh.
    let within_skew = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: now + CLOCK_SKEW_SECONDS,
        expires_at: now + CLOCK_SKEW_SECONDS + 3600,
        sequence: 1,
    }
    .sign(&key);
    let ads_within = [within_skew];
    let sel_ok = select_freshest(&ads_within, &subject, now).unwrap();
    assert!(!sel_ok.degraded);

    // Issued 1 second beyond CLOCK_SKEW_SECONDS is degraded.
    let past_skew = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: now + CLOCK_SKEW_SECONDS + 1,
        expires_at: now + CLOCK_SKEW_SECONDS + 3601,
        sequence: 2,
    }
    .sign(&key);
    let ads_past = [past_skew];
    let sel_skew = select_freshest(&ads_past, &subject, now).unwrap();
    assert!(sel_skew.degraded);

    // At exact expires_at, ad is degraded; 1 second earlier it is fresh.
    let exact = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: now - 100,
        expires_at: now,
        sequence: 3,
    }
    .sign(&key);
    assert!(
        !select_freshest(&[exact.clone()], &subject, now - 1)
            .unwrap()
            .degraded
    );
    assert!(select_freshest(&[exact], &subject, now).unwrap().degraded);
}
