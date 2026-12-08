#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::CborError;
use id_core::world_definition::WorldDefinitionError;

#[test]
fn every_error_variant_maps_to_expected_class_and_non_empty_display() {
    let cases = [
        (
            WorldDefinitionError::Cbor(CborError::UnknownCriticalField {
                field: "x".to_owned(),
            }),
            "malformed",
        ),
        (
            WorldDefinitionError::Field {
                field: "signer_id",
                problem: "must not be empty",
            },
            "malformed",
        ),
        (
            WorldDefinitionError::UnsupportedVersion(9),
            "unsupported_version",
        ),
        (
            WorldDefinitionError::UnsupportedCore {
                core: "content".to_owned(),
            },
            "unsupported_core",
        ),
        (
            WorldDefinitionError::MissingParent { version: 3 },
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
