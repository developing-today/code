#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::world_definition::{
    CoreKind, SignedWorldDefinition, WorldDefinition, WorldDefinitionError,
};

/// Sets one label field of a definition under test.
type LabelSetter = fn(&mut WorldDefinition, String);

fn base_def() -> WorldDefinition {
    WorldDefinition {
        world_id: ContentId::new(HashProfile::RawBlake3_256, [0x10; 32]),
        signer_id: "signer-a".to_owned(),
        signer_key_id: "key-a".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "coord-v1".to_owned(),
        root_ref: ContentId::new(HashProfile::RawBlake3_256, [0x20; 32]),
        presentation_profile: "pres-v1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 42,
        valid_from: None,
        valid_until: None,
        key_history_ref: None,
    }
}

#[test]
fn rejects_empty_values_for_every_label_field() {
    let key = SigningKey::from_bytes(&[0x12; 32]);
    let cases: [(&'static str, LabelSetter); 4] = [
        ("signer_id", |d, v| d.signer_id = v),
        ("signer_key_id", |d, v| d.signer_key_id = v),
        ("coordinate_profile", |d, v| d.coordinate_profile = v),
        ("presentation_profile", |d, v| d.presentation_profile = v),
    ];
    for (field, setter) in cases {
        let mut def = base_def();
        setter(&mut def, String::new());
        let err = SignedWorldDefinition::sign(def, &key).unwrap_err();
        assert_eq!(
            err,
            WorldDefinitionError::Field {
                field,
                problem: "must not be empty",
            }
        );
        assert_eq!(err.class(), "malformed");
    }
}

#[test]
fn accepts_256_byte_labels_and_rejects_257_byte_labels() {
    let key = SigningKey::from_bytes(&[0x13; 32]);
    let max_ok = "a".repeat(256);
    let too_long = "a".repeat(257);

    let mut ok_def = base_def();
    ok_def.signer_id = max_ok.clone();
    ok_def.signer_key_id = max_ok.clone();
    ok_def.coordinate_profile = max_ok.clone();
    ok_def.presentation_profile = max_ok;
    SignedWorldDefinition::sign(ok_def, &key)
        .unwrap()
        .verify()
        .unwrap();

    let cases: [(&'static str, LabelSetter); 4] = [
        ("signer_id", |d, v| d.signer_id = v),
        ("signer_key_id", |d, v| d.signer_key_id = v),
        ("coordinate_profile", |d, v| d.coordinate_profile = v),
        ("presentation_profile", |d, v| d.presentation_profile = v),
    ];
    for (field, setter) in cases {
        let mut def = base_def();
        setter(&mut def, too_long.clone());
        let err = SignedWorldDefinition::sign(def, &key).unwrap_err();
        assert_eq!(
            err,
            WorldDefinitionError::Field {
                field,
                problem: "is too long",
            }
        );
    }
}
