#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_core::world_definition` signed coordinate-world
//! definitions, Ed25519 verification, canonical CBOR round-trips, and
//! signer-local trust policy separation (Refs #10278).

use std::error::Error;

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::world_definition::{
    CoreKind, RECORD_VERSION, SignedWorldDefinition, WORLD_DEFINITION_DOMAIN, WorldDefinition,
    WorldDefinitionError,
};

const fn cid(byte: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [byte; 32])
}

fn sample_definition() -> WorldDefinition {
    WorldDefinition {
        world_id: cid(0x11),
        signer_id: "signer-local-1".to_owned(),
        signer_key_id: "key-v1".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "array-coord/v1".to_owned(),
        root_ref: cid(0x22),
        presentation_profile: "roc-surface/v1".to_owned(),
        version: 1,
        parent_definition: None,
        issued_at: 1_700_000_000,
        valid_from: Some(1_700_000_000),
        valid_until: Some(1_700_086_400),
        key_history_ref: Some(cid(0x33)),
    }
}

#[test]
fn core_kind_tokens_and_validity_window_helpers_match_contract() {
    assert_eq!(CoreKind::Array.token(), "array");
    assert!(CoreKind::Array.is_array() && !CoreKind::Array.is_content());
    assert_eq!(CoreKind::Content.token(), "content");
    assert!(CoreKind::Content.is_content() && !CoreKind::Content.is_array());
    assert_eq!(RECORD_VERSION, 1);
    assert_eq!(WORLD_DEFINITION_DOMAIN, "id-world-definition-v1");

    let def = sample_definition();
    assert!(def.is_initial_version());
    assert!(def.has_validity_window());
    assert!(!def.is_valid_at(1_699_999_999));
    assert!(def.is_valid_at(1_700_000_000));
    assert!(def.is_valid_at(1_700_086_400));
    assert!(!def.is_valid_at(1_700_086_401));
}

#[test]
fn sign_verify_cbor_round_trip_and_trust_policy_separation() {
    let key = SigningKey::from_bytes(&[0x42; 32]);
    let def = sample_definition();

    let signed = SignedWorldDefinition::sign(def.clone(), &key).unwrap();
    assert_eq!(signed.domain(), WORLD_DEFINITION_DOMAIN);
    assert!(!signed.trusts_globally());
    assert!(signed.verify().is_ok());

    // Local trust policy is separate from signature validity.
    assert!(signed.trust_policy_result(true).is_ok());
    let denied = signed.trust_policy_result(false).unwrap_err();
    assert_eq!(denied, WorldDefinitionError::TrustDenied);
    assert_eq!(denied.class(), "trust_denied");
    assert!(denied.is_trust_error());
    assert!(!denied.is_crypto_error());

    // Canonical CBOR encode/decode preserves exact signed record and verifies cleanly.
    let encoded = signed.encode().unwrap();
    let decoded = SignedWorldDefinition::decode(&encoded).unwrap();
    assert_eq!(decoded, signed);
    assert!(decoded.verify().is_ok());

    // Tampering with signature or metadata fails verification with BadSignature.
    let mut bad_sig = decoded.clone();
    bad_sig.signature[0] ^= 0xFF;
    let sig_err = bad_sig.verify().unwrap_err();
    assert_eq!(sig_err, WorldDefinitionError::BadSignature);
    assert_eq!(sig_err.class(), "bad_signature");
    assert!(sig_err.is_crypto_error());
    assert!(!sig_err.is_trust_error());
    let err_obj: &dyn Error = &sig_err;
    assert!(err_obj.source().is_none());

    let mut tampered_root = decoded;
    tampered_root.definition.root_ref = cid(0x99);
    assert_eq!(
        tampered_root.verify(),
        Err(WorldDefinitionError::BadSignature)
    );
    assert_eq!(
        tampered_root.trust_policy_result(true),
        Err(WorldDefinitionError::BadSignature)
    );
}

#[test]
fn validation_rejects_content_core_missing_parent_zero_version_and_inverted_window() {
    let key = SigningKey::from_bytes(&[0x55; 32]);

    let mut wrong_core = sample_definition();
    wrong_core.core = CoreKind::Content;
    let core_err = SignedWorldDefinition::sign(wrong_core, &key).unwrap_err();
    assert_eq!(
        core_err,
        WorldDefinitionError::UnsupportedCore {
            core: "content".to_owned(),
        }
    );
    assert_eq!(core_err.class(), "unsupported_core");

    let mut v2_no_parent = sample_definition();
    v2_no_parent.version = 2;
    v2_no_parent.parent_definition = None;
    let parent_err = SignedWorldDefinition::sign(v2_no_parent, &key).unwrap_err();
    assert_eq!(
        parent_err,
        WorldDefinitionError::MissingParent { version: 2 }
    );
    assert_eq!(parent_err.class(), "missing_parent");

    let mut v2_with_parent = sample_definition();
    v2_with_parent.version = 2;
    v2_with_parent.parent_definition = Some(cid(0x01));
    assert!(!v2_with_parent.is_initial_version());
    assert!(SignedWorldDefinition::sign(v2_with_parent, &key).is_ok());

    let mut zero_ver = sample_definition();
    zero_ver.version = 0;
    assert_eq!(
        SignedWorldDefinition::sign(zero_ver, &key),
        Err(WorldDefinitionError::Field {
            field: "version",
            problem: "must be positive",
        })
    );

    let mut inverted_window = sample_definition();
    inverted_window.valid_from = Some(2_000);
    inverted_window.valid_until = Some(1_000);
    assert_eq!(
        SignedWorldDefinition::sign(inverted_window, &key),
        Err(WorldDefinitionError::Field {
            field: "valid_until",
            problem: "must not precede valid_from",
        })
    );

    let mut empty_label = sample_definition();
    empty_label.signer_id.clear();
    assert_eq!(
        SignedWorldDefinition::sign(empty_label, &key),
        Err(WorldDefinitionError::Field {
            field: "signer_id",
            problem: "must not be empty",
        })
    );
}
