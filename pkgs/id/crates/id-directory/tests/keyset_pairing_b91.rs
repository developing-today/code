#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset_pairing::{DeviceQr, EnrolAccept, EnrolOffer};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_pub(k: &SigningKey) -> String {
    hex_encode(&k.verifying_key().to_bytes())
}

#[test]
fn enrol_offer_and_accept_qr_round_trip_produces_verified_record() {
    let admin = key(41);
    let device = key(42);
    let prev = "ab".repeat(32);

    let offer = EnrolOffer::mint(&hex_pub(&admin), &hex_pub(&admin), &prev, 2, "field-tablet")
        .expect("mint offer");
    let offer_qr = offer.qr_payload().expect("offer qr");
    let parsed_offer = EnrolOffer::parse(&offer_qr).expect("parse offer");
    assert_eq!(parsed_offer, offer);

    let accept = parsed_offer.accept(&device).expect("accept");
    let accept_qr = accept.qr_payload().expect("accept qr");
    let parsed_accept = EnrolAccept::parse(&accept_qr).expect("parse accept");
    assert_eq!(parsed_accept, accept);
    assert!(parsed_accept.verify().is_ok());

    let record = parsed_accept.record(&admin).expect("produce record");
    assert!(record.verify().is_ok());
}

#[test]
fn enrol_offer_rejects_zero_lamport_and_uppercase_hex_keys() {
    let admin = key(43);
    let prev = "cd".repeat(32);
    assert!(EnrolOffer::mint(&hex_pub(&admin), &hex_pub(&admin), &prev, 0, "dev").is_err());

    let upper = hex_pub(&admin).to_uppercase();
    assert!(EnrolOffer::mint(&upper, &hex_pub(&admin), &prev, 2, "dev").is_err());
}

#[test]
fn device_qr_round_trips_and_rejects_wrong_scheme() {
    let device = key(44);
    let qr = DeviceQr::for_key(&device);
    let payload = qr.qr_payload();
    assert_eq!(DeviceQr::parse(&payload).expect("parse device qr"), qr);
    assert!(DeviceQr::parse("https://example.com/?device=abc").is_err());
}
