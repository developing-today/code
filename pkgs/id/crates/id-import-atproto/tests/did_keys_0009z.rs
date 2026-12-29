#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::did::{AtprotoKey, DidDocument, base58_decode, base58_encode};
use serde_json::json;

#[test]
fn base58_handles_empty_leading_zeros_and_invalid_alphabet() {
    assert_eq!(base58_encode(&[]), "");
    assert_eq!(base58_decode("").unwrap(), Vec::<u8>::new());
    assert_eq!(base58_encode(&[0, 0, 0]), "111");
    assert_eq!(base58_decode("111").unwrap(), vec![0, 0, 0]);

    for bad in ["0", "O", "I", "l", "abc+def", " "] {
        assert!(base58_decode(bad).is_err(), "expected error for {bad:?}");
    }
}

#[test]
fn atproto_key_rejects_bad_prefix_length_and_uncompressed_bytes() {
    assert!(AtprotoKey::parse_did_key("did:plc:abc").is_err());
    assert!(AtprotoKey::from_public_key_multibase("uNotBase58").is_err());
    assert!(AtprotoKey::from_multicodec_bytes(&[0xe7, 0x01, 0x02]).is_err());

    // 35 bytes with wrong compressed point tag (0x04 instead of 0x02/0x03).
    let mut bad_tag = vec![0xe7, 0x01, 0x04];
    bad_tag.extend_from_slice(&[1u8; 32]);
    assert!(AtprotoKey::from_multicodec_bytes(&bad_tag).is_err());

    // 35 bytes with unknown multicodec prefix.
    let mut bad_codec = vec![0x99, 0x99, 0x02];
    bad_codec.extend_from_slice(&[1u8; 32]);
    assert!(AtprotoKey::from_multicodec_bytes(&bad_codec).is_err());

    // Valid secp256k1 key roundtrips through multicodec and did:key.
    let sk = k256::ecdsa::SigningKey::from_slice(&[7u8; 32]).unwrap();
    let compressed = sk.verifying_key().to_sec1_point(true);
    let mut raw = [0u8; 33];
    raw.copy_from_slice(compressed.as_bytes());
    let key = AtprotoKey::Secp256k1(raw);
    assert_eq!(
        AtprotoKey::from_multicodec_bytes(&key.to_multicodec_bytes()).unwrap(),
        key
    );
    assert_eq!(AtprotoKey::parse_did_key(&key.did_key()).unwrap(), key);
}

#[test]
fn did_document_extracts_p256_key_and_multiple_handles() {
    let sk = p256::ecdsa::SigningKey::from_slice(&[9u8; 32]).unwrap();
    let compressed = sk.verifying_key().to_sec1_point(true);
    let mut raw = [0u8; 33];
    raw.copy_from_slice(compressed.as_bytes());
    let key = AtprotoKey::P256(raw);
    let multibase = key.did_key().strip_prefix("did:key:").unwrap().to_owned();

    let doc_json = json!({
        "id": "did:plc:p256example1234567890",
        "alsoKnownAs": ["at://bob.example.com", "https://ignored.example.com", "at://bob.alt"],
        "verificationMethod": [{
            "id": "did:plc:p256example1234567890#atproto",
            "type": "Multikey",
            "controller": "did:plc:p256example1234567890",
            "publicKeyMultibase": multibase
        }],
        "service": [{
            "id": "#atproto_pds",
            "type": "AtprotoPersonalDataServer",
            "serviceEndpoint": "https://pds.bob.example"
        }]
    });

    let doc = DidDocument::from_json(&doc_json).unwrap();
    assert_eq!(
        doc.handles(),
        vec!["bob.example.com".to_owned(), "bob.alt".to_owned()]
    );
    assert_eq!(doc.atproto_key().unwrap(), key);
    assert_eq!(doc.pds_endpoint().unwrap(), "https://pds.bob.example");
}
