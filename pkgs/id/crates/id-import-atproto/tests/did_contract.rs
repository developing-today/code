#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::did::{AtprotoKey, DidDocument, base58_decode, base58_encode};
use serde_json::json;

#[test]
fn base58_and_atproto_key_multicodec_roundtrip() {
    let encoded = base58_encode(&[0, 0, 1, 2, 3, 255]);
    assert!(encoded.starts_with("11"));
    assert_eq!(base58_decode(&encoded).unwrap(), vec![0, 0, 1, 2, 3, 255]);
    assert!(base58_decode("0OIl").is_err());

    let sk = p256::ecdsa::SigningKey::from_slice(&[5u8; 32]).unwrap();
    let compressed = sk.verifying_key().to_sec1_point(true);
    let mut raw = [0u8; 33];
    raw.copy_from_slice(compressed.as_bytes());
    let key = AtprotoKey::P256(raw);

    let did_key = key.did_key();
    assert_eq!(AtprotoKey::parse_did_key(&did_key).unwrap(), key);
    let mc = key.to_multicodec_bytes();
    assert_eq!(AtprotoKey::from_multicodec_bytes(&mc).unwrap(), key);
    assert_eq!(key.compressed_bytes(), &raw);
}

#[test]
fn did_document_from_json_extracts_handles_key_and_pds() {
    let sk = k256::ecdsa::SigningKey::from_slice(&[11u8; 32]).unwrap();
    let compressed = sk.verifying_key().to_sec1_point(true);
    let mut raw = [0u8; 33];
    raw.copy_from_slice(compressed.as_bytes());
    let key = AtprotoKey::Secp256k1(raw);
    let multibase = key.did_key().strip_prefix("did:key:").unwrap().to_owned();

    let doc_json = json!({
        "id": "did:plc:example1234567890abcd",
        "alsoKnownAs": ["at://alice.example.com"],
        "verificationMethod": [{
            "id": "did:plc:example1234567890abcd#atproto",
            "type": "Multikey",
            "controller": "did:plc:example1234567890abcd",
            "publicKeyMultibase": multibase
        }],
        "service": [{
            "id": "#atproto_pds",
            "type": "AtprotoPersonalDataServer",
            "serviceEndpoint": "https://pds.example.com"
        }]
    });

    let doc = DidDocument::from_json(&doc_json).unwrap();
    assert_eq!(doc.handles(), vec!["alice.example.com".to_owned()]);
    assert_eq!(doc.atproto_key().unwrap(), key);
    assert_eq!(doc.pds_endpoint().unwrap(), "https://pds.example.com");
}
