#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{
    AdMinter, MAX_TTL_SECONDS, RECOMMENDED_TTL_SECONDS, SequenceFile, SignedAdvertisement,
    TransportEntry, TransportKind,
};

fn sample_transports() -> Vec<TransportEntry> {
    vec![TransportEntry {
        kind: TransportKind::Tcp,
        endpoint: "203.0.113.20:443".to_string(),
        priority: 20,
        broker: None,
    }]
}

#[test]
fn minter_mints_verifiable_ads_and_clamps_excessive_ttl() {
    let dir = tempfile::tempdir().unwrap();
    let key = SigningKey::from_bytes(&[16u8; 32]);
    let minter = AdMinter::new(
        key,
        SequenceFile::new(dir.path().join("seq")),
        RECOMMENDED_TTL_SECONDS,
    );

    let b1 = minter.mint(sample_transports(), 1_700_000_000).unwrap();
    let s1: SignedAdvertisement = serde_json::from_slice(&b1).unwrap();
    let a1 = s1.verify(&minter.subject()).unwrap();
    assert_eq!(a1.sequence, 1);
    assert_eq!(a1.expires_at - a1.issued_at, RECOMMENDED_TTL_SECONDS);

    let b2 = minter.mint(sample_transports(), 1_700_000_010).unwrap();
    let s2: SignedAdvertisement = serde_json::from_slice(&b2).unwrap();
    assert_eq!(s2.verify(&minter.subject()).unwrap().sequence, 2);

    let clamped_minter = AdMinter::new(
        SigningKey::from_bytes(&[17u8; 32]),
        SequenceFile::new(dir.path().join("seq2")),
        MAX_TTL_SECONDS * 4,
    );
    let bc = clamped_minter
        .mint(sample_transports(), 1_700_000_000)
        .unwrap();
    let sc: SignedAdvertisement = serde_json::from_slice(&bc).unwrap();
    let ac = sc.verify(&clamped_minter.subject()).unwrap();
    assert_eq!(ac.expires_at - ac.issued_at, MAX_TTL_SECONDS);
}
