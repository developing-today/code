#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset_pairing::{DeviceQr, EnrolAccept, EnrolOffer};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_pub(k: &SigningKey) -> String {
    k.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn enrol_offer_and_accept_qr_round_trip_produces_verified_record() {
    let admin = key(50);
    let device = key(51);
    let prev_hash = "ab".repeat(32);

    let offer = EnrolOffer::mint(&hex_pub(&admin), &hex_pub(&admin), &prev_hash, 1, "tablet")
        .expect("mint offer");
    let offer_qr = offer.qr_payload().expect("offer qr");
    let parsed_offer = EnrolOffer::parse(&offer_qr).expect("parse offer qr");
    assert_eq!(parsed_offer, offer);

    let accept = parsed_offer.accept(&device).expect("device accepts");
    let accept_qr = accept.qr_payload().expect("accept qr");
    let parsed_accept = EnrolAccept::parse(&accept_qr).expect("parse accept qr");
    assert_eq!(parsed_accept, accept);
    assert!(parsed_accept.verify().is_ok());

    let record = parsed_accept.record(&admin).expect("admin signs record");
    assert!(record.verify().is_ok());
    assert_eq!(record.lamport, 1);
}

#[test]
fn device_qr_round_trips_and_rejects_malformed_payload() {
    let device = key(52);
    let qr = DeviceQr::for_key(&device);
    assert_eq!(qr.device_key, hex_pub(&device));

    let payload = qr.qr_payload();
    let parsed = DeviceQr::parse(&payload).expect("parse device qr");
    assert_eq!(parsed, qr);

    assert!(DeviceQr::parse("id:wrong?key=1234").is_err());
}

#[test]
fn enrol_offer_rejects_invalid_prev_hash_or_empty_label() {
    let admin = key(53);
    assert!(EnrolOffer::mint(&hex_pub(&admin), &hex_pub(&admin), "short", 1, "phone").is_err());
    assert!(
        EnrolOffer::mint(
            &hex_pub(&admin),
            &hex_pub(&admin),
            &"cd".repeat(32),
            1,
            "   "
        )
        .is_err()
    );
}
