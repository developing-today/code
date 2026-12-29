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
fn sign_rejects_content_core_zero_version_missing_parent_and_zero_issued_at() {
    let key = SigningKey::from_bytes(&[11u8; 32]);

    let mut content_core = base_def();
    content_core.core = CoreKind::Content;
    assert_eq!(
        SignedWorldDefinition::sign(content_core, &key),
        Err(WorldDefinitionError::UnsupportedCore {
            core: "content".to_owned(),
        })
    );

    let mut zero_ver = base_def();
    zero_ver.version = 0;
    assert_eq!(
        SignedWorldDefinition::sign(zero_ver, &key),
        Err(WorldDefinitionError::Field {
            field: "version",
            problem: "must be positive",
        })
    );

    let mut missing_parent = base_def();
    missing_parent.version = 2;
    assert_eq!(
        SignedWorldDefinition::sign(missing_parent, &key),
        Err(WorldDefinitionError::MissingParent { version: 2 })
    );

    let mut zero_issued = base_def();
    zero_issued.issued_at = 0;
    assert_eq!(
        SignedWorldDefinition::sign(zero_issued, &key),
        Err(WorldDefinitionError::Field {
            field: "issued_at",
            problem: "must be positive",
        })
    );
}
