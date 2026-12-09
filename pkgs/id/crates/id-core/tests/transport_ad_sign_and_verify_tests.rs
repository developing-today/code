#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{
    AD_DOMAIN, TransportAdvertisement, TransportEntry, TransportKind,
};

#[test]
fn sign_verify_canonical_bytes_and_priority_ordering() {
    let key = SigningKey::from_bytes(&[10u8; 32]);
    let subject = TransportAdvertisement::subject_for(&key.verifying_key());
    let ad = TransportAdvertisement {
        subject: subject.clone(),
        transports: vec![
            TransportEntry {
                kind: TransportKind::Websocket,
                endpoint: "wss://edge.example/ws".to_string(),
                priority: 50,
                broker: None,
            },
            TransportEntry {
                kind: TransportKind::HttpConnect,
                endpoint: "https://proxy.example:443".to_string(),
                priority: 40,
                broker: Some("proxy-fp".to_string()),
            },
            TransportEntry {
                kind: TransportKind::Udp,
                endpoint: "203.0.113.10:51820".to_string(),
                priority: 10,
                broker: None,
            },
            TransportEntry {
                kind: TransportKind::Tcp,
                endpoint: "203.0.113.10:443".to_string(),
                priority: 30,
                broker: None,
            },
            TransportEntry {
                kind: TransportKind::RelayUdp,
                endpoint: "relay.example:51820".to_string(),
                priority: 20,
                broker: Some("relay-fp".to_string()),
            },
        ],
        issued_at: 1_700_000_000,
        expires_at: 1_700_003_600,
        sequence: 1,
    };

    assert_eq!(ad.canonical_bytes(), ad.canonical_bytes());
    assert!(ad.signing_bytes().starts_with(AD_DOMAIN));

    let signed = ad.sign(&key);
    let verified = signed.verify(&subject).unwrap();
    let ordered: Vec<TransportKind> = verified
        .ordered_transports()
        .iter()
        .map(|t| t.kind)
        .collect();
    assert_eq!(
        ordered,
        vec![
            TransportKind::Udp,
            TransportKind::RelayUdp,
            TransportKind::Tcp,
            TransportKind::HttpConnect,
            TransportKind::Websocket,
        ]
    );
}
