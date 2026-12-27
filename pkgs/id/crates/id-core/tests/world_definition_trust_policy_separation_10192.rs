#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::world_definition::{
    CoreKind, SignedWorldDefinition, WorldDefinition, WorldDefinitionError,
};

fn sample_signed() -> SignedWorldDefinition {
    let key = SigningKey::from_bytes(&[0x31; 32]);
    let def = WorldDefinition {
        world_id: ContentId::new(HashProfile::RawBlake3_256, [1; 32]),
        signer_id: "signer-policy".to_owned(),
        signer_key_id: "key-policy".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "coord-v1".to_owned(),
        root_ref: ContentId::new(HashProfile::RawBlake3_256, [2; 32]),
        presentation_profile: "pres-v1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 1234,
        valid_from: None,
        valid_until: None,
        key_history_ref: None,
    };
    SignedWorldDefinition::sign(def, &key).unwrap()
}

#[test]
fn valid_signature_respects_local_trust_policy_and_never_trusts_globally() {
    let signed = sample_signed();
    assert!(!signed.trusts_globally());
    assert_eq!(signed.trust_policy_result(true), Ok(()));
    let denied = signed.trust_policy_result(false).unwrap_err();
    assert_eq!(denied, WorldDefinitionError::TrustDenied);
    assert_eq!(denied.class(), "trust_denied");
}

#[test]
fn trusted_policy_cannot_override_invalid_signature() {
    let mut signed = sample_signed();
    signed.signature[63] ^= 0x80;
    assert_eq!(
        signed.trust_policy_result(true).unwrap_err(),
        WorldDefinitionError::BadSignature
    );
    assert_eq!(
        signed.trust_policy_result(false).unwrap_err(),
        WorldDefinitionError::BadSignature
    );
}
