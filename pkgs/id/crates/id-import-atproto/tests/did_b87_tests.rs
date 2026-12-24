#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::did::{AtprotoKey, DidDocument, base58_decode, base58_encode};

#[test]
fn base58_encode_and_decode_roundtrip_including_leading_zeros() {
    let input = [0u8, 0, 1, 2, 3, 250, 255];
    let encoded = base58_encode(&input);
    assert!(encoded.starts_with("11"));
    assert_eq!(base58_decode(&encoded).unwrap(), input);
    assert!(base58_decode("0OIl").is_err());
}

#[test]
fn atproto_key_multicodec_and_did_key_roundtrip() {
    let mut compressed = [0u8; 33];
    compressed[0] = 0x02;
    compressed[32] = 0x01;

    let key = AtprotoKey::Secp256k1(compressed);
    let mc = key.to_multicodec_bytes();
    assert_eq!(mc.len(), 35);
    assert_eq!(AtprotoKey::from_multicodec_bytes(&mc).unwrap(), key);

    let did_key = key.did_key();
    assert!(did_key.starts_with("did:key:z"));
    assert_eq!(AtprotoKey::parse_did_key(&did_key).unwrap(), key);
    assert_eq!(key.compressed_bytes(), &compressed);

    assert!(AtprotoKey::parse_did_key("did:plc:abc").is_err());
    assert!(AtprotoKey::from_multicodec_bytes(&[0u8; 10]).is_err());
}

#[test]
fn did_document_parses_handles_and_pds_endpoint() {
    let mut compressed = [0u8; 33];
    compressed[0] = 0x02;
    compressed[32] = 0x05;
    let key = AtprotoKey::P256(compressed);
    let multibase = key.did_key().strip_prefix("did:key:").unwrap().to_string();

    let json = serde_json::json!({
        "id": "did:plc:exampleb87",
        "alsoKnownAs": ["at://alice.example.com"],
        "verificationMethod": [{
            "id": "did:plc:exampleb87#atproto",
            "type": "Multikey",
            "controller": "did:plc:exampleb87",
            "publicKeyMultibase": multibase
        }],
        "service": [{
            "id": "#atproto_pds",
            "type": "AtprotoPersonalDataServer",
            "serviceEndpoint": "https://pds.example.com"
        }]
    });

    let doc = DidDocument::from_json(&json).unwrap();
    assert_eq!(doc.id, "did:plc:exampleb87");
    assert_eq!(doc.handles(), vec!["alice.example.com".to_string()]);
    assert_eq!(doc.atproto_key().unwrap(), key);
    assert_eq!(doc.pds_endpoint().unwrap(), "https://pds.example.com");
}
