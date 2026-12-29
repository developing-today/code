#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived table tests for `id_core::world_definition`.

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::world_definition::{
    CoreKind, RECORD_VERSION, SignedWorldDefinition, WORLD_DEFINITION_DOMAIN, WorldDefinition,
    WorldDefinitionError,
};

fn sample_content_id(fill: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [fill; 32])
}

fn sample_signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_definition() -> WorldDefinition {
    WorldDefinition {
        world_id: sample_content_id(0x11),
        signer_id: "signer-alpha".to_owned(),
        signer_key_id: "key-v1".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "array-v1".to_owned(),
        root_ref: sample_content_id(0x22),
        presentation_profile: "present-v1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 1_700_000_000,
        valid_from: Some(1_700_000_000),
        valid_until: Some(1_800_000_000),
        key_history_ref: Some(sample_content_id(0x33)),
    }
}

#[test]
fn spec_table_world_definition_constants_and_core_kind() {
    assert_eq!(WORLD_DEFINITION_DOMAIN, "id-world-definition-v1");
    assert_eq!(RECORD_VERSION, 1);

    let cases = [
        (CoreKind::Content, "content", false, true),
        (CoreKind::Array, "array", true, false),
    ];
    for (core, token, is_array, is_content) in cases {
        assert_eq!(core.token(), token);
        assert_eq!(core.is_array(), is_array);
        assert_eq!(core.is_content(), is_content);
    }
}

#[test]
fn spec_table_world_definition_version_and_validity_window() {
    let mut def = sample_definition();
    assert!(def.is_initial_version());
    assert!(def.has_validity_window());

    let window_cases = [
        (1_699_999_999, false),
        (1_700_000_000, true),
        (1_750_000_000, true),
        (1_800_000_000, true),
        (1_800_000_001, false),
    ];
    for (now, expected) in window_cases {
        assert_eq!(def.is_valid_at(now), expected, "now={now}");
    }

    def.version = 2;
    def.valid_from = None;
    def.valid_until = None;
    assert!(!def.is_initial_version());
    assert!(!def.has_validity_window());
    assert!(def.is_valid_at(0));
    assert!(def.is_valid_at(u64::MAX));
}

#[test]
fn spec_table_signed_world_definition_sign_verify_encode_decode_and_trust() {
    let key = sample_signing_key(7);
    let def = sample_definition();

    let signed = SignedWorldDefinition::sign(def.clone(), &key).unwrap();
    assert_eq!(signed.domain(), WORLD_DEFINITION_DOMAIN);
    assert_eq!(signed.definition, def);
    assert_eq!(signed.signer_key, key.verifying_key().to_bytes());
    assert!(!signed.trusts_globally());
    assert!(signed.verify().is_ok());

    assert_eq!(signed.trust_policy_result(true), Ok(()));
    assert_eq!(
        signed.trust_policy_result(false),
        Err(WorldDefinitionError::TrustDenied)
    );

    let encoded = signed.encode().unwrap();
    let decoded = SignedWorldDefinition::decode(&encoded).unwrap();
    assert_eq!(decoded, signed);
    assert!(decoded.verify().is_ok());
    assert_eq!(decoded.encode().unwrap(), encoded);
}

#[test]
fn spec_table_world_definition_validation_rejection_matrix() {
    let key = sample_signing_key(9);

    let mut wrong_core = sample_definition();
    wrong_core.core = CoreKind::Content;
    assert_eq!(
        SignedWorldDefinition::sign(wrong_core, &key).unwrap_err(),
        WorldDefinitionError::UnsupportedCore {
            core: "content".to_owned(),
        }
    );

    let mut zero_version = sample_definition();
    zero_version.version = 0;
    assert_eq!(
        SignedWorldDefinition::sign(zero_version, &key).unwrap_err(),
        WorldDefinitionError::Field {
            field: "version",
            problem: "must be positive",
        }
    );

    let mut missing_parent = sample_definition();
    missing_parent.version = 2;
    missing_parent.parent_definition = None;
    assert_eq!(
        SignedWorldDefinition::sign(missing_parent, &key).unwrap_err(),
        WorldDefinitionError::MissingParent { version: 2 }
    );

    let mut valid_v2 = sample_definition();
    valid_v2.version = 2;
    valid_v2.parent_definition = Some(sample_content_id(0x44));
    assert!(SignedWorldDefinition::sign(valid_v2, &key).is_ok());

    let mut zero_issued = sample_definition();
    zero_issued.issued_at = 0;
    assert_eq!(
        SignedWorldDefinition::sign(zero_issued, &key).unwrap_err(),
        WorldDefinitionError::Field {
            field: "issued_at",
            problem: "must be positive",
        }
    );

    let mut empty_signer = sample_definition();
    empty_signer.signer_id.clear();
    assert_eq!(
        SignedWorldDefinition::sign(empty_signer, &key).unwrap_err(),
        WorldDefinitionError::Field {
            field: "signer_id",
            problem: "must not be empty",
        }
    );

    let mut inverted_window = sample_definition();
    inverted_window.valid_from = Some(200);
    inverted_window.valid_until = Some(100);
    assert_eq!(
        SignedWorldDefinition::sign(inverted_window, &key).unwrap_err(),
        WorldDefinitionError::Field {
            field: "valid_until",
            problem: "must not precede valid_from",
        }
    );
}

#[test]
fn spec_table_world_definition_tamper_and_error_classification() {
    let key = sample_signing_key(11);
    let mut tampered_sig = SignedWorldDefinition::sign(sample_definition(), &key).unwrap();
    tampered_sig.signature[0] ^= 0x01;
    assert_eq!(
        tampered_sig.verify(),
        Err(WorldDefinitionError::BadSignature)
    );
    assert_eq!(
        tampered_sig.trust_policy_result(true),
        Err(WorldDefinitionError::BadSignature)
    );

    let mut tampered_field = SignedWorldDefinition::sign(sample_definition(), &key).unwrap();
    tampered_field.definition.signer_id = "signer-beta".to_owned();
    assert_eq!(
        tampered_field.verify(),
        Err(WorldDefinitionError::BadSignature)
    );

    let decode_err = SignedWorldDefinition::decode(&[0xff]).unwrap_err();
    assert_eq!(decode_err.class(), "malformed");
    assert!(!decode_err.is_trust_error());
    assert!(!decode_err.is_crypto_error());

    let err_cases = [
        (
            WorldDefinitionError::Field {
                field: "version",
                problem: "must be positive",
            },
            "malformed",
            false,
            false,
        ),
        (
            WorldDefinitionError::UnsupportedVersion(99),
            "unsupported_version",
            false,
            false,
        ),
        (
            WorldDefinitionError::UnsupportedCore {
                core: "content".to_owned(),
            },
            "unsupported_core",
            false,
            false,
        ),
        (
            WorldDefinitionError::MissingParent { version: 2 },
            "missing_parent",
            false,
            false,
        ),
        (
            WorldDefinitionError::BadSignature,
            "bad_signature",
            false,
            true,
        ),
        (WorldDefinitionError::BadKey, "bad_key", false, true),
        (
            WorldDefinitionError::TrustDenied,
            "trust_denied",
            true,
            false,
        ),
    ];
    for (err, expected_class, is_trust, is_crypto) in err_cases {
        assert_eq!(err.class(), expected_class);
        assert_eq!(err.is_trust_error(), is_trust);
        assert_eq!(err.is_crypto_error(), is_crypto);
        assert!(!err.to_string().is_empty());
    }
}
