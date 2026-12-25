#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::world_definition::{
    CoreKind, SignedWorldDefinition, WorldDefinition, WorldDefinitionError,
};

fn signed_cbor_entries() -> Vec<(Value, Value)> {
    let key = SigningKey::from_bytes(&[0x41; 32]);
    let def = WorldDefinition {
        world_id: ContentId::new(HashProfile::RawBlake3_256, [3; 32]),
        signer_id: "signer-cbor".to_owned(),
        signer_key_id: "key-cbor".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "coord-v1".to_owned(),
        root_ref: ContentId::new(HashProfile::RawBlake3_256, [4; 32]),
        presentation_profile: "pres-v1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 77,
        valid_from: None,
        valid_until: None,
        key_history_ref: None,
    };
    let bytes = SignedWorldDefinition::sign(def, &key)
        .unwrap()
        .encode()
        .unwrap();
    let Value::Map(entries) = decode_canonical(&bytes).unwrap() else {
        panic!("expected CBOR map");
    };
    entries
}

fn encode_sorted_map(mut entries: Vec<(Value, Value)>) -> Vec<u8> {
    entries.sort_by_cached_key(|(k, _)| encode_canonical(k).unwrap());
    encode_canonical(&Value::Map(entries)).unwrap()
}

#[test]
fn rejects_unsupported_record_version_and_unknown_critical_field() {
    let mut bad_v = signed_cbor_entries();
    for (k, v) in &mut bad_v {
        if k == &Value::Text("v".to_owned()) {
            *v = Value::UInt(2);
        }
    }
    let err = SignedWorldDefinition::decode(&encode_sorted_map(bad_v)).unwrap_err();
    assert_eq!(err, WorldDefinitionError::UnsupportedVersion(2));
    assert_eq!(err.class(), "unsupported_version");

    let mut extra = signed_cbor_entries();
    extra.push((Value::Text("unexpected_key".to_owned()), Value::UInt(1)));
    let err_extra = SignedWorldDefinition::decode(&encode_sorted_map(extra)).unwrap_err();
    assert_eq!(
        err_extra,
        WorldDefinitionError::Cbor(CborError::UnknownCriticalField {
            field: "unexpected_key".to_owned(),
        })
    );
}

#[test]
fn rejects_non_map_root_and_wrong_domain_fails_verify() {
    let non_map = encode_canonical(&Value::UInt(99)).unwrap();
    assert_eq!(
        SignedWorldDefinition::decode(&non_map).unwrap_err(),
        WorldDefinitionError::Field {
            field: "record",
            problem: "must be a map",
        }
    );

    let mut wrong_domain = signed_cbor_entries();
    for (k, v) in &mut wrong_domain {
        if k == &Value::Text("domain".to_owned()) {
            *v = Value::Text("other-domain-v1".to_owned());
        }
    }
    let decoded = SignedWorldDefinition::decode(&encode_sorted_map(wrong_domain)).unwrap();
    assert_eq!(decoded.domain(), "other-domain-v1");
    assert_eq!(
        decoded.verify().unwrap_err(),
        WorldDefinitionError::BadSignature
    );
}
