#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset_file::KeysetFile;
use id_directory::keyset_pairing::{EnrolAccept, EnrolOffer};
use tempfile::tempdir;

#[test]
fn qr_enrolment_offer_accept_and_complete_flow() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("enrol.jsonl");
    let admin = SigningKey::from_bytes(&[30u8; 32]);
    let new_dev = SigningKey::from_bytes(&[31u8; 32]);
    let new_dev_hex = hex_encode(&new_dev.verifying_key().to_bytes());

    let (mut kf, _) = KeysetFile::open_or_migrate(&path, &admin).unwrap();
    let offer = kf.enrol_offer(&admin, "tablet").unwrap();
    let offer_qr = offer.qr_payload().unwrap();
    let parsed_offer = EnrolOffer::parse(&offer_qr).unwrap();
    assert_eq!(parsed_offer, offer);

    let accept = parsed_offer.accept(&new_dev).unwrap();
    accept.verify().unwrap();
    let accept_qr = accept.qr_payload().unwrap();
    let parsed_accept = EnrolAccept::parse(&accept_qr).unwrap();
    assert_eq!(parsed_accept, accept);

    let rec = kf.complete_enrol(&admin, &parsed_accept).unwrap();
    // KeysetFile genesis is lamport 0 (keyset_file::open_or_migrate signs it
    // with lamport 0), so the enrolment record minted from the offer is 1.
    assert_eq!(rec.lamport, 1);
    assert!(kf.state().unwrap().is_device(&new_dev_hex));

    // Replaying the same offer against the now-advanced head is rejected as stale.
    assert!(kf.complete_enrol(&admin, &parsed_accept).is_err());
}
