#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::world_definition::{
    CoreKind, SignedWorldDefinition, WORLD_DEFINITION_DOMAIN, WorldDefinition,
};

#[test]
fn signed_world_definition_roundtrips_cbor_and_verifies() {
    let key = SigningKey::from_bytes(&[10u8; 32]);
    let v1 = WorldDefinition {
        world_id: raw_content_id(b"world-1"),
        signer_id: "alice".to_owned(),
        signer_key_id: "k1".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "array/v1".to_owned(),
        root_ref: raw_content_id(b"root-v1"),
        presentation_profile: "text/1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 1_700_000_000,
        valid_from: Some(1_700_000_000),
        valid_until: Some(1_800_000_000),
        key_history_ref: Some(raw_content_id(b"kh-1")),
    };

    let signed_v1 = SignedWorldDefinition::sign(v1.clone(), &key).unwrap();
    assert_eq!(signed_v1.domain(), WORLD_DEFINITION_DOMAIN);
    assert!(signed_v1.verify().is_ok());

    let encoded = signed_v1.encode().unwrap();
    let decoded = SignedWorldDefinition::decode(&encoded).unwrap();
    assert_eq!(decoded, signed_v1);
    assert!(decoded.verify().is_ok());

    let v2 = WorldDefinition {
        version: 2,
        parent_definition: Some(raw_content_id(&encoded)),
        root_ref: raw_content_id(b"root-v2"),
        ..v1
    };
    let signed_v2 = SignedWorldDefinition::sign(v2, &key).unwrap();
    let enc_v2 = signed_v2.encode().unwrap();
    let dec_v2 = SignedWorldDefinition::decode(&enc_v2).unwrap();
    assert_eq!(dec_v2, signed_v2);
    assert!(dec_v2.verify().is_ok());
}
