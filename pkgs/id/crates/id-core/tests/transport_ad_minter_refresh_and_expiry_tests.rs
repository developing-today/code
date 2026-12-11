#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{
    AdMinter, SequenceFile, SignedAdvertisement, TransportEntry, TransportKind,
};

fn transports(port: u16) -> Vec<TransportEntry> {
    vec![TransportEntry {
        kind: TransportKind::Udp,
        endpoint: format!("203.0.113.30:{port}"),
        priority: 10,
        broker: None,
    }]
}

#[test]
fn refresh_and_current_bytes_manage_sequence_and_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let minter = AdMinter::new(
        SigningKey::from_bytes(&[18u8; 32]),
        SequenceFile::new(dir.path().join("seq")),
        600,
    );
    let now = 1_700_000_000;

    assert!(minter.current_bytes(now).unwrap().is_none());

    let b1 = minter.refresh(transports(51820), now).unwrap();
    let b1_again = minter.refresh(transports(51820), now + 100).unwrap();
    assert_eq!(b1, b1_again);
    let s1: SignedAdvertisement = serde_json::from_slice(&b1_again).unwrap();
    assert_eq!(s1.advertisement.sequence, 1);

    // Transport change bumps sequence.
    let b2 = minter.refresh(transports(51821), now + 200).unwrap();
    let s2: SignedAdvertisement = serde_json::from_slice(&b2).unwrap();
    assert_eq!(s2.advertisement.sequence, 2);

    // Expiry triggers remint inside current_bytes.
    let b3 = minter.current_bytes(now + 200 + 600).unwrap().unwrap();
    let s3: SignedAdvertisement = serde_json::from_slice(&b3).unwrap();
    assert_eq!(s3.advertisement.sequence, 3);
    assert_eq!(s3.advertisement.issued_at, now + 800);
}
