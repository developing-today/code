#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::world_definition::{
    CoreKind, SignedWorldDefinition, WorldDefinition, WorldDefinitionError,
};

fn base_def() -> WorldDefinition {
    WorldDefinition {
        world_id: raw_content_id(b"world"),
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
    }
}

#[test]
fn sign_rejects_empty_or_oversized_labels_and_inverted_validity_window() {
    let key = SigningKey::from_bytes(&[12u8; 32]);

    let mut empty_signer = base_def();
    empty_signer.signer_id.clear();
    assert_eq!(
        SignedWorldDefinition::sign(empty_signer, &key),
        Err(WorldDefinitionError::Field {
            field: "signer_id",
            problem: "must not be empty",
        })
    );

    let mut long_prof = base_def();
    long_prof.presentation_profile = "a".repeat(257);
    assert_eq!(
        SignedWorldDefinition::sign(long_prof, &key),
        Err(WorldDefinitionError::Field {
            field: "presentation_profile",
            problem: "is too long",
        })
    );

    let mut inverted = base_def();
    inverted.valid_from = Some(500);
    inverted.valid_until = Some(499);
    assert_eq!(
        SignedWorldDefinition::sign(inverted, &key),
        Err(WorldDefinitionError::Field {
            field: "valid_until",
            problem: "must not precede valid_from",
        })
    );

    let mut equal_window = base_def();
    equal_window.valid_from = Some(500);
    equal_window.valid_until = Some(500);
    assert!(SignedWorldDefinition::sign(equal_window, &key).is_ok());
}
