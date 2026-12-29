#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::world_definition::{
    CoreKind, SignedWorldDefinition, WorldDefinition, WorldDefinitionError,
};

fn base_def() -> WorldDefinition {
    WorldDefinition {
        world_id: ContentId::new(HashProfile::RawBlake3_256, [0xaa; 32]),
        signer_id: "signer-tamper".to_owned(),
        signer_key_id: "key-1".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "coord-v1".to_owned(),
        root_ref: ContentId::new(HashProfile::RawBlake3_256, [0xbb; 32]),
        presentation_profile: "pres-v1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 999,
        valid_from: None,
        valid_until: None,
        key_history_ref: None,
    }
}

#[test]
fn tampered_signature_byte_fails_verification() {
    let key = SigningKey::from_bytes(&[0x21; 32]);
    let mut signed = SignedWorldDefinition::sign(base_def(), &key).unwrap();
    signed.signature[0] ^= 0x01;
    let err = signed.verify().unwrap_err();
    assert_eq!(err, WorldDefinitionError::BadSignature);
    assert_eq!(err.class(), "bad_signature");
}

#[test]
fn mutated_payload_fields_fail_verification() {
    let key = SigningKey::from_bytes(&[0x22; 32]);
    let original = SignedWorldDefinition::sign(base_def(), &key).unwrap();

    let mut mod_root = original.clone();
    mod_root.definition.root_ref = ContentId::new(HashProfile::RawBlake3_256, [0xcc; 32]);
    assert_eq!(
        mod_root.verify().unwrap_err(),
        WorldDefinitionError::BadSignature
    );

    let mut mod_signer = original.clone();
    mod_signer.definition.signer_id = "other-signer".to_owned();
    assert_eq!(
        mod_signer.verify().unwrap_err(),
        WorldDefinitionError::BadSignature
    );

    let mut mod_issued = original;
    mod_issued.definition.issued_at = 1000;
    assert_eq!(
        mod_issued.verify().unwrap_err(),
        WorldDefinitionError::BadSignature
    );
}

#[test]
fn substituted_verifying_key_fails_verification() {
    let key_a = SigningKey::from_bytes(&[0x23; 32]);
    let key_b = SigningKey::from_bytes(&[0x24; 32]);
    let mut signed = SignedWorldDefinition::sign(base_def(), &key_a).unwrap();
    signed.signer_key = key_b.verifying_key().to_bytes();
    assert_eq!(
        signed.verify().unwrap_err(),
        WorldDefinitionError::BadSignature
    );
}
