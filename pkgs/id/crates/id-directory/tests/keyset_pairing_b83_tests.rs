#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset_pairing::{DeviceQr, EnrolAccept, EnrolOffer};

#[test]
fn enrol_offer_and_accept_qr_payload_roundtrip_and_verify() {
    let admin = SigningKey::from_bytes(&[61u8; 32]);
    let device = SigningKey::from_bytes(&[62u8; 32]);
    let admin_hex = hex_encode(&admin.verifying_key().to_bytes());
    let prev = "a".repeat(64);

    let offer = EnrolOffer::mint(&admin_hex, &admin_hex, &prev, 1, "work-laptop")
        .expect("mint offer");
    let offer_qr = offer.qr_payload().expect("offer qr");
    let offer_back = EnrolOffer::parse(&offer_qr).expect("parse offer qr");
    assert_eq!(offer_back, offer);

    let accept = offer_back.accept(&device).expect("device accepts offer");
    assert!(accept.verify().is_ok());

    let accept_qr = accept.qr_payload().expect("accept qr");
    let accept_back = EnrolAccept::parse(&accept_qr).expect("parse accept qr");
    assert_eq!(accept_back, accept);
    assert!(accept_back.verify().is_ok());

    let record = accept_back.record(&admin).expect("admin signs record");
    assert!(record.verify().is_ok());
}

#[test]
fn enrol_offer_refuses_lamport_zero_and_bad_label() {
    let admin = SigningKey::from_bytes(&[63u8; 32]);
    let admin_hex = hex_encode(&admin.verifying_key().to_bytes());
    let prev = "b".repeat(64);

    assert!(EnrolOffer::mint(&admin_hex, &admin_hex, &prev, 0, "phone").is_err());
    assert!(EnrolOffer::mint(&admin_hex, &admin_hex, &prev, 1, "   ").is_err());
    assert!(EnrolOffer::mint(&admin_hex, &admin_hex, &prev, 1, "bad\nlabel").is_err());
}

#[test]
fn device_qr_encodes_verifying_key_hex() {
    let device = SigningKey::from_bytes(&[64u8; 32]);
    let expected_hex = hex_encode(&device.verifying_key().to_bytes());
    let qr = DeviceQr::for_key(&device);
    assert_eq!(qr.device_key, expected_hex);
    assert!(qr.qr_payload().contains(&expected_hex));
}
