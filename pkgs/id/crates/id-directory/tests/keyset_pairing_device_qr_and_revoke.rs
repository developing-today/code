#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset_file::KeysetFile;
use id_directory::keyset_pairing::DeviceQr;
use tempfile::tempdir;

#[test]
fn device_qr_roundtrip_and_revoke_scanned() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("revoke.jsonl");
    let admin = SigningKey::from_bytes(&[35u8; 32]);
    let dev2 = SigningKey::from_bytes(&[36u8; 32]);
    let dev2_hex = hex_encode(&dev2.verifying_key().to_bytes());

    let (mut kf, _) = KeysetFile::open_or_migrate(&path, &admin).unwrap();
    let offer = kf.enrol_offer(&admin, "spare").unwrap();
    let accept = offer.accept(&dev2).unwrap();
    kf.complete_enrol(&admin, &accept).unwrap();
    assert!(kf.state().unwrap().is_device(&dev2_hex));

    let qr = DeviceQr::for_key(&dev2);
    let payload = qr.qr_payload();
    let parsed = DeviceQr::parse(&payload).unwrap();
    assert_eq!(parsed, qr);
    assert!(DeviceQr::parse("invalid-device-qr").is_err());

    kf.revoke_scanned(&admin, &parsed, "decommissioned")
        .unwrap();
    assert!(!kf.state().unwrap().is_device(&dev2_hex));
}
