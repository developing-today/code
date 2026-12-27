#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_definition::{
    CoreKind, RECORD_VERSION, WORLD_DEFINITION_DOMAIN, WorldDefinitionError,
};

#[test]
fn constants_core_kind_and_error_classes_match_contract() {
    assert_eq!(WORLD_DEFINITION_DOMAIN, "id-world-definition-v1");
    assert_eq!(RECORD_VERSION, 1);
    assert_eq!(CoreKind::Content.token(), "content");
    assert_eq!(CoreKind::Array.token(), "array");

    let cases = [
        (
            WorldDefinitionError::Field {
                field: "version",
                problem: "must be positive",
            },
            "malformed",
        ),
        (
            WorldDefinitionError::UnsupportedVersion(2),
            "unsupported_version",
        ),
        (
            WorldDefinitionError::UnsupportedCore {
                core: "content".to_owned(),
            },
            "unsupported_core",
        ),
        (
            WorldDefinitionError::MissingParent { version: 2 },
            "missing_parent",
        ),
        (WorldDefinitionError::BadSignature, "bad_signature"),
        (WorldDefinitionError::BadKey, "bad_key"),
        (WorldDefinitionError::TrustDenied, "trust_denied"),
    ];

    for (err, expected_class) in cases {
        assert_eq!(err.class(), expected_class);
        assert!(!err.to_string().is_empty());
    }
}
