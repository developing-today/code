#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::world_definition::{
    CoreKind, RECORD_VERSION, SignedWorldDefinition, WORLD_DEFINITION_DOMAIN, WorldDefinition,
};

const fn cid(seed: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [seed; 32])
}

fn sample_v1() -> WorldDefinition {
    WorldDefinition {
        world_id: cid(0x11),
        signer_id: "signer-alpha".to_owned(),
        signer_key_id: "key-1".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "coord-v1".to_owned(),
        root_ref: cid(0x22),
        presentation_profile: "pres-v1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 1_700_000_000,
        valid_from: None,
        valid_until: None,
        key_history_ref: None,
    }
}

#[test]
fn core_kind_tokens_and_constants_match_contract() {
    assert_eq!(WORLD_DEFINITION_DOMAIN, "id-world-definition-v1");
    assert_eq!(RECORD_VERSION, 1);
    assert_eq!(CoreKind::Content.token(), "content");
    assert_eq!(CoreKind::Array.token(), "array");
}

#[test]
fn v1_sign_verify_and_cbor_roundtrip_is_deterministic() {
    let key = SigningKey::from_bytes(&[0x33; 32]);
    let signed = SignedWorldDefinition::sign(sample_v1(), &key).unwrap();
    assert_eq!(signed.domain(), WORLD_DEFINITION_DOMAIN);
    assert!(!signed.trusts_globally());
    signed.verify().unwrap();

    let encoded_a = signed.encode().unwrap();
    let encoded_b = signed.encode().unwrap();
    assert_eq!(encoded_a, encoded_b);

    let decoded = SignedWorldDefinition::decode(&encoded_a).unwrap();
    assert_eq!(decoded, signed);
    decoded.verify().unwrap();
}

#[test]
fn v2_with_all_optional_fields_roundtrips_cleanly() {
    let key = SigningKey::from_bytes(&[0x44; 32]);
    let mut def = sample_v1();
    def.version = 2;
    def.parent_definition = Some(cid(0x55));
    def.valid_from = Some(1_700_000_000);
    def.valid_until = Some(1_800_000_000);
    def.key_history_ref = Some(cid(0x66));

    let signed = SignedWorldDefinition::sign(def, &key).unwrap();
    let bytes = signed.encode().unwrap();
    let decoded = SignedWorldDefinition::decode(&bytes).unwrap();
    assert_eq!(decoded, signed);
    decoded.verify().unwrap();
}
