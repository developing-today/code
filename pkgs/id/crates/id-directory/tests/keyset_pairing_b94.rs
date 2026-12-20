#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset_pairing::{DeviceQr, EnrolAccept, EnrolOffer};

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn enrol_offer_and_accept_qr_payloads_round_trip_and_verify() {
    let admin = SigningKey::from_bytes(&[20; 32]);
    let device = SigningKey::from_bytes(&[21; 32]);
    let id = hex_key(&admin);
    let prev = "c".repeat(64);

    let offer = EnrolOffer::mint(&id, &id, &prev, 2, "tablet").unwrap();
    let offer_qr = offer.qr_payload().unwrap();
    assert_eq!(EnrolOffer::parse(&offer_qr).unwrap(), offer);

    let accept = offer.accept(&device).unwrap();
    let accept_qr = accept.qr_payload().unwrap();
    let parsed_accept = EnrolAccept::parse(&accept_qr).unwrap();
    assert_eq!(parsed_accept, accept);
    assert!(parsed_accept.verify().is_ok());

    let rec = parsed_accept.record(&admin).unwrap();
    assert!(rec.verify().is_ok());
}

#[test]
fn mint_rejects_lamport_zero_and_bad_label() {
    let admin = SigningKey::from_bytes(&[22; 32]);
    let id = hex_key(&admin);
    let prev = "d".repeat(64);
    assert!(EnrolOffer::mint(&id, &id, &prev, 0, "tablet").is_err());
    assert!(EnrolOffer::mint(&id, &id, &prev, 1, "").is_err());
    assert!(EnrolOffer::mint(&id, &id, &prev, 1, "bad\nlabel").is_err());
}

#[test]
fn device_qr_round_trips_and_rejects_garbage() {
    let device = SigningKey::from_bytes(&[23; 32]);
    let qr = DeviceQr::for_key(&device);
    let payload = qr.qr_payload();
    assert_eq!(DeviceQr::parse(&payload).unwrap(), qr);
    assert!(DeviceQr::parse("not-a-device-qr").is_err());
}
