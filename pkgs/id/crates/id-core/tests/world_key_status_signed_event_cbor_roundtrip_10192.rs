#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::world_key_status::{
    KEY_HISTORY_DOMAIN, KeyEventKind, KeyHistoryEvent, KeyStatusError, RevocationReason,
    SignedKeyHistoryEvent,
};

#[test]
fn all_three_event_kinds_roundtrip_through_canonical_cbor() {
    let sk1 = SigningKey::from_bytes(&[10; 32]);
    let sk2 = SigningKey::from_bytes(&[11; 32]);

    let events = [
        KeyHistoryEvent {
            signer_id: "s1".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Introduced,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: None,
            effective_at: 100,
            sequence: 1,
        },
        KeyHistoryEvent {
            signer_id: "s1".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Rotated,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: Some("k2".to_owned()),
            successor_key: Some(sk2.verifying_key().to_bytes()),
            reason: None,
            effective_at: 200,
            sequence: 2,
        },
        KeyHistoryEvent {
            signer_id: "s1".to_owned(),
            signer_key_id: "k1".to_owned(),
            kind: KeyEventKind::Revoked,
            key: sk1.verifying_key().to_bytes(),
            successor_key_id: None,
            successor_key: None,
            reason: Some(RevocationReason::Compromised),
            effective_at: 150,
            sequence: 3,
        },
    ];

    for event in events {
        let signed = SignedKeyHistoryEvent::sign(event, &sk1).unwrap();
        assert_eq!(signed.domain(), KEY_HISTORY_DOMAIN);
        let bytes = signed.encode().unwrap();
        let decoded = SignedKeyHistoryEvent::decode(&bytes).unwrap();
        assert_eq!(decoded, signed);
        decoded.verify().unwrap();
    }
}

#[test]
fn rejects_unsupported_version_and_tampered_signature() {
    let sk = SigningKey::from_bytes(&[12; 32]);
    let event = KeyHistoryEvent {
        signer_id: "s1".to_owned(),
        signer_key_id: "k1".to_owned(),
        kind: KeyEventKind::Introduced,
        key: sk.verifying_key().to_bytes(),
        successor_key_id: None,
        successor_key: None,
        reason: None,
        effective_at: 10,
        sequence: 1,
    };
    let mut signed = SignedKeyHistoryEvent::sign(event, &sk).unwrap();
    let bytes = signed.encode().unwrap();

    let Value::Map(mut entries) = decode_canonical(&bytes).unwrap() else {
        panic!("expected CBOR map");
    };
    for (k, v) in &mut entries {
        if k == &Value::Text("v".to_owned()) {
            *v = Value::UInt(2);
        }
    }
    entries.sort_by_cached_key(|(k, _)| encode_canonical(k).unwrap());
    let bad_bytes = encode_canonical(&Value::Map(entries)).unwrap();
    assert_eq!(
        SignedKeyHistoryEvent::decode(&bad_bytes).unwrap_err(),
        KeyStatusError::UnsupportedVersion(2)
    );

    signed.signature[0] ^= 0xff;
    assert_eq!(signed.verify().unwrap_err(), KeyStatusError::BadSignature);
}
