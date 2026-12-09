#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::cell::RefCell;
use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{
    RendezvousSubstrate, Substrate, TransportAdvertisement, WellKnownSubstrate, rendezvous_url,
    well_known_url,
};

#[test]
fn https_substrates_fetch_expected_urls_and_handle_bad_payloads() {
    let key = SigningKey::from_bytes(&[22u8; 32]);
    let subject = TransportAdvertisement::subject_for(&key.verifying_key());
    let signed = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![],
        issued_at: 1_700_000_000,
        expires_at: 1_700_003_600,
        sequence: 7,
    }
    .sign(&key);
    let payload = serde_json::to_vec(&signed).unwrap();

    let seen_wk = RefCell::new(String::new());
    let wk = WellKnownSubstrate::new("id.example", |url: &str| {
        *seen_wk.borrow_mut() = url.to_string();
        Some(payload.clone())
    });
    let got_wk = wk.fetch(&subject).unwrap();
    assert_eq!(*seen_wk.borrow(), well_known_url("id.example", &subject));
    assert_eq!(got_wk.advertisement.sequence, 7);

    let seen_rdv = RefCell::new(String::new());
    let rdv = RendezvousSubstrate::new("https://rdv.example/", |url: &str| {
        *seen_rdv.borrow_mut() = url.to_string();
        Some(b"not-valid-json".to_vec())
    });
    assert!(rdv.fetch(&subject).is_none());
    assert_eq!(
        *seen_rdv.borrow(),
        rendezvous_url("https://rdv.example", &subject)
    );

    let empty = WellKnownSubstrate::new("down.example", |_url: &str| None);
    assert!(empty.fetch(&subject).is_none());
}
