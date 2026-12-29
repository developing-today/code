#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::world_definition::{
    CoreKind, SignedWorldDefinition, WorldDefinition, WorldDefinitionError,
};

#[test]
fn trust_policy_is_local_and_runs_after_signature_verification() {
    let key = SigningKey::from_bytes(&[14u8; 32]);
    let def = WorldDefinition {
        world_id: raw_content_id(b"world-trust"),
        signer_id: "alice".to_owned(),
        signer_key_id: "k1".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "array/v1".to_owned(),
        root_ref: raw_content_id(b"root"),
        presentation_profile: "text/1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 100,
        valid_from: None,
        valid_until: None,
        key_history_ref: None,
    };

    let signed = SignedWorldDefinition::sign(def, &key).unwrap();
    assert!(!signed.trusts_globally());
    assert_eq!(signed.trust_policy_result(true), Ok(()));
    assert_eq!(
        signed.trust_policy_result(false),
        Err(WorldDefinitionError::TrustDenied)
    );

    let mut bad = signed;
    bad.signature[63] ^= 0x80;
    assert_eq!(
        bad.trust_policy_result(true),
        Err(WorldDefinitionError::BadSignature)
    );
    assert_eq!(
        bad.trust_policy_result(false),
        Err(WorldDefinitionError::BadSignature)
    );
}
