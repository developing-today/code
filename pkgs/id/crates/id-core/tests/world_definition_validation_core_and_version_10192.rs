#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::world_definition::{
    CoreKind, SignedWorldDefinition, WorldDefinition, WorldDefinitionError,
};

const fn cid(seed: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [seed; 32])
}

fn base_def() -> WorldDefinition {
    WorldDefinition {
        world_id: cid(1),
        signer_id: "signer-a".to_owned(),
        signer_key_id: "key-a".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "coord-v1".to_owned(),
        root_ref: cid(2),
        presentation_profile: "pres-v1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 100,
        valid_from: None,
        valid_until: None,
        key_history_ref: None,
    }
}

#[test]
fn rejects_content_core_as_unsupported_core() {
    let key = SigningKey::from_bytes(&[7; 32]);
    let mut def = base_def();
    def.core = CoreKind::Content;
    let err = SignedWorldDefinition::sign(def, &key).unwrap_err();
    assert_eq!(
        err,
        WorldDefinitionError::UnsupportedCore {
            core: "content".to_owned()
        }
    );
    assert_eq!(err.class(), "unsupported_core");
}

#[test]
fn rejects_zero_version_and_missing_parent_after_v1() {
    let key = SigningKey::from_bytes(&[8; 32]);
    let mut v0 = base_def();
    v0.version = 0;
    let err_v0 = SignedWorldDefinition::sign(v0, &key).unwrap_err();
    assert_eq!(
        err_v0,
        WorldDefinitionError::Field {
            field: "version",
            problem: "must be positive",
        }
    );

    let mut v2 = base_def();
    v2.version = 2;
    v2.parent_definition = None;
    let err_v2 = SignedWorldDefinition::sign(v2, &key).unwrap_err();
    assert_eq!(err_v2, WorldDefinitionError::MissingParent { version: 2 });
    assert_eq!(err_v2.class(), "missing_parent");
}

#[test]
fn rejects_zero_issued_at_and_inverted_validity_window_but_allows_equal_bounds() {
    let key = SigningKey::from_bytes(&[9; 32]);
    let mut zero_ts = base_def();
    zero_ts.issued_at = 0;
    assert_eq!(
        SignedWorldDefinition::sign(zero_ts, &key).unwrap_err(),
        WorldDefinitionError::Field {
            field: "issued_at",
            problem: "must be positive",
        }
    );

    let mut inverted = base_def();
    inverted.valid_from = Some(500);
    inverted.valid_until = Some(499);
    assert_eq!(
        SignedWorldDefinition::sign(inverted, &key).unwrap_err(),
        WorldDefinitionError::Field {
            field: "valid_until",
            problem: "must not precede valid_from",
        }
    );

    let mut equal = base_def();
    equal.valid_from = Some(500);
    equal.valid_until = Some(500);
    SignedWorldDefinition::sign(equal, &key)
        .unwrap()
        .verify()
        .unwrap();
}
