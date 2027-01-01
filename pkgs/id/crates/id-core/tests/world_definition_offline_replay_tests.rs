//! Defensive offline-replay integration tests for `id_core::world_definition`.
//!
//! Covers canonical CBOR round-trip determinism, strict signature tamper rejection,
//! foreign domain rejection, unknown critical field and unsupported version fail-closed
//! decoding, version-chain parent requirements, validity-window boundary semantics,
//! local trust-policy separation, and label length bounds.
//!
//! Refs #10278, #17999, #3447

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::world_definition::{
    CoreKind, RECORD_VERSION, SignedWorldDefinition, WORLD_DEFINITION_DOMAIN, WorldDefinition,
    WorldDefinitionError,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn content_id(byte: u8) -> ContentId {
    let profile = HashProfile::from_token("raw-blake3-256").unwrap();
    ContentId::new(profile, [byte; DIGEST_BYTES])
}

fn sample_definition(
    version: u64,
    parent_definition: Option<ContentId>,
    issued_at: u64,
    valid_from: Option<u64>,
    valid_until: Option<u64>,
) -> WorldDefinition {
    WorldDefinition {
        world_id: content_id(0x11),
        signer_id: "signer-replay-alpha".to_owned(),
        signer_key_id: "key-2026-01".to_owned(),
        core: CoreKind::Array,
        coordinate_profile: "array-v1".to_owned(),
        root_ref: content_id(0x22),
        presentation_profile: "default-v1".to_owned(),
        version,
        parent_definition,
        issued_at,
        valid_from,
        valid_until,
        key_history_ref: Some(content_id(0x44)),
    }
}

fn canonical_map(mut entries: Vec<(Value, Value)>) -> Value {
    entries.sort_by(|(l, _), (r, _)| {
        let lb = encode_canonical(l).unwrap();
        let rb = encode_canonical(r).unwrap();
        lb.len().cmp(&rb.len()).then_with(|| lb.cmp(&rb))
    });
    Value::Map(entries)
}

#[test]
fn offline_replay_signed_cbor_roundtrip_is_byte_deterministic_and_idempotent() {
    let key = signing_key(0x31);
    let def = sample_definition(
        1,
        None,
        1_800_000_000,
        Some(1_800_000_000),
        Some(1_800_086_400),
    );
    let signed = SignedWorldDefinition::sign(def, &key).unwrap();

    let encoded_first = signed.encode().unwrap();
    let decoded = SignedWorldDefinition::decode(&encoded_first).unwrap();
    assert_eq!(decoded, signed);
    assert_eq!(decoded.domain(), WORLD_DEFINITION_DOMAIN);
    assert!(!decoded.trusts_globally());

    decoded.verify().unwrap();
    decoded.verify().unwrap();

    let encoded_second = decoded.encode().unwrap();
    assert_eq!(encoded_first, encoded_second);
}

#[test]
fn offline_replay_tampering_any_signed_field_or_signature_fails_strict_verification() {
    let key = signing_key(0x32);
    let other_key = signing_key(0x33);
    let def = sample_definition(
        2,
        Some(content_id(0x33)),
        1_800_000_100,
        Some(1_800_000_000),
        Some(1_800_090_000),
    );
    let signed = SignedWorldDefinition::sign(def, &key).unwrap();
    signed.verify().unwrap();

    let mut bad_root = signed.clone();
    bad_root.definition.root_ref = content_id(0x99);
    assert_eq!(bad_root.verify(), Err(WorldDefinitionError::BadSignature));

    let mut bad_version = signed.clone();
    bad_version.definition.version = 3;
    assert_eq!(
        bad_version.verify(),
        Err(WorldDefinitionError::BadSignature)
    );

    let mut bad_issued = signed.clone();
    bad_issued.definition.issued_at += 1;
    assert_eq!(bad_issued.verify(), Err(WorldDefinitionError::BadSignature));

    let mut bad_until = signed.clone();
    bad_until.definition.valid_until = Some(1_800_090_001);
    assert_eq!(bad_until.verify(), Err(WorldDefinitionError::BadSignature));

    let mut swapped_key = signed.clone();
    swapped_key.signer_key = other_key.verifying_key().to_bytes();
    assert_eq!(
        swapped_key.verify(),
        Err(WorldDefinitionError::BadSignature)
    );

    let mut flipped_sig = signed;
    flipped_sig.signature[0] ^= 0x01;
    assert_eq!(
        flipped_sig.verify(),
        Err(WorldDefinitionError::BadSignature)
    );
}

#[test]
fn offline_replay_foreign_domain_in_cbor_decodes_but_fails_verify_with_bad_signature() {
    let key = signing_key(0x34);
    let def = sample_definition(1, None, 1_800_000_200, None, None);
    let signed = SignedWorldDefinition::sign(def, &key).unwrap();
    let raw = signed.encode().unwrap();

    let Value::Map(entries) = decode_canonical(&raw).unwrap() else {
        panic!("expected canonical CBOR map");
    };
    let mutated_entries: Vec<(Value, Value)> = entries
        .into_iter()
        .map(|(k, v)| {
            if matches!(&k, Value::Text(s) if s == "domain") {
                (k, Value::Text("id-world-definition-foreign-v9".to_owned()))
            } else {
                (k, v)
            }
        })
        .collect();
    let mutated_bytes = encode_canonical(&canonical_map(mutated_entries)).unwrap();

    let decoded = SignedWorldDefinition::decode(&mutated_bytes).unwrap();
    assert_eq!(decoded.domain(), "id-world-definition-foreign-v9");
    assert_eq!(decoded.verify(), Err(WorldDefinitionError::BadSignature));
    assert_eq!(
        decoded.trust_policy_result(true),
        Err(WorldDefinitionError::BadSignature)
    );
}

#[test]
fn offline_replay_unknown_critical_field_and_unsupported_record_version_fail_closed() {
    let key = signing_key(0x35);
    let def = sample_definition(1, None, 1_800_000_300, None, None);
    let signed = SignedWorldDefinition::sign(def, &key).unwrap();
    let raw = signed.encode().unwrap();

    let Value::Map(base_entries) = decode_canonical(&raw).unwrap() else {
        panic!("expected canonical CBOR map");
    };

    let mut with_unknown = base_entries.clone();
    with_unknown.push((Value::Text("replay_nonce".to_owned()), Value::UInt(42)));
    let unknown_bytes = encode_canonical(&canonical_map(with_unknown)).unwrap();
    assert_eq!(
        SignedWorldDefinition::decode(&unknown_bytes),
        Err(WorldDefinitionError::Cbor(
            CborError::UnknownCriticalField {
                field: "replay_nonce".to_owned(),
            }
        ))
    );

    let future_version_entries: Vec<(Value, Value)> = base_entries
        .into_iter()
        .map(|(k, v)| {
            if matches!(&k, Value::Text(s) if s == "v") {
                (k, Value::UInt(RECORD_VERSION + 1))
            } else {
                (k, v)
            }
        })
        .collect();
    let future_bytes = encode_canonical(&canonical_map(future_version_entries)).unwrap();
    assert_eq!(
        SignedWorldDefinition::decode(&future_bytes),
        Err(WorldDefinitionError::UnsupportedVersion(RECORD_VERSION + 1))
    );
}

#[test]
fn offline_replay_version_chain_requires_parent_and_rejects_content_core() {
    let key = signing_key(0x36);

    let zero_ver = sample_definition(0, None, 1_800_000_400, None, None);
    assert_eq!(
        SignedWorldDefinition::sign(zero_ver, &key),
        Err(WorldDefinitionError::Field {
            field: "version",
            problem: "must be positive",
        })
    );

    let missing_parent = sample_definition(2, None, 1_800_000_400, None, None);
    assert_eq!(
        SignedWorldDefinition::sign(missing_parent, &key),
        Err(WorldDefinitionError::MissingParent { version: 2 })
    );

    let mut content_core = sample_definition(1, None, 1_800_000_400, None, None);
    content_core.core = CoreKind::Content;
    assert_eq!(
        SignedWorldDefinition::sign(content_core, &key),
        Err(WorldDefinitionError::UnsupportedCore {
            core: "content".to_owned(),
        })
    );

    // Characterizes current behavior: v1 does not forbid a dangling/self parent_definition.
    let v1_with_parent = sample_definition(1, Some(content_id(0x11)), 1_800_000_400, None, None);
    let signed_v1_parent = SignedWorldDefinition::sign(v1_with_parent, &key).unwrap();
    signed_v1_parent.verify().unwrap();
}

#[test]
fn offline_replay_validity_window_boundaries_and_verify_independence() {
    let key = signing_key(0x37);

    let inverted = sample_definition(1, None, 1_000, Some(2_000), Some(1_999));
    assert_eq!(
        SignedWorldDefinition::sign(inverted, &key),
        Err(WorldDefinitionError::Field {
            field: "valid_until",
            problem: "must not precede valid_from",
        })
    );

    let zero_issued = sample_definition(1, None, 0, None, None);
    assert_eq!(
        SignedWorldDefinition::sign(zero_issued, &key),
        Err(WorldDefinitionError::Field {
            field: "issued_at",
            problem: "must be positive",
        })
    );

    let bounded = sample_definition(1, None, 1_000, Some(1_000), Some(2_000));
    let signed = SignedWorldDefinition::sign(bounded, &key).unwrap();
    signed.verify().unwrap();
    assert!(!signed.definition.is_valid_at(999));
    assert!(signed.definition.is_valid_at(1_000));
    assert!(signed.definition.is_valid_at(2_000));
    assert!(!signed.definition.is_valid_at(2_001));

    // Characterizes current behavior: verify() is clock-free and admits issued_at > valid_until;
    // offline replay verifiers must explicitly combine verify() with definition.is_valid_at(now).
    let already_expired = sample_definition(1, None, 3_000, Some(1_000), Some(2_000));
    let signed_expired = SignedWorldDefinition::sign(already_expired, &key).unwrap();
    signed_expired.verify().unwrap();
    assert!(!signed_expired.definition.is_valid_at(3_000));
}

#[test]
fn offline_replay_local_trust_policy_remains_strictly_separate_from_signature_validity() {
    let key = signing_key(0x38);
    let def = sample_definition(1, None, 1_800_000_500, None, None);
    let signed = SignedWorldDefinition::sign(def, &key).unwrap();

    assert_eq!(signed.trust_policy_result(true), Ok(()));
    let denied = signed.trust_policy_result(false).unwrap_err();
    assert_eq!(denied, WorldDefinitionError::TrustDenied);
    assert!(denied.is_trust_error());
    assert!(!denied.is_crypto_error());
    assert_eq!(denied.class(), "trust_denied");

    // Cryptographic rejection must take precedence even when local trust is false.
    let mut tampered = signed;
    tampered.signature[63] ^= 0x80;
    let crypto_err = tampered.trust_policy_result(false).unwrap_err();
    assert_eq!(crypto_err, WorldDefinitionError::BadSignature);
    assert!(crypto_err.is_crypto_error());
    assert!(!crypto_err.is_trust_error());
    assert_eq!(crypto_err.class(), "bad_signature");
}

#[test]
fn offline_replay_label_bounds_enforce_empty_and_256_byte_limits() {
    let key = signing_key(0x39);

    let mut empty_signer = sample_definition(1, None, 1_800_000_600, None, None);
    empty_signer.signer_id.clear();
    assert_eq!(
        SignedWorldDefinition::sign(empty_signer, &key),
        Err(WorldDefinitionError::Field {
            field: "signer_id",
            problem: "must not be empty",
        })
    );

    let mut overlong_profile = sample_definition(1, None, 1_800_000_600, None, None);
    overlong_profile.presentation_profile = "p".repeat(257);
    assert_eq!(
        SignedWorldDefinition::sign(overlong_profile, &key),
        Err(WorldDefinitionError::Field {
            field: "presentation_profile",
            problem: "is too long",
        })
    );

    let mut exact_max = sample_definition(1, None, 1_800_000_600, None, None);
    exact_max.presentation_profile = "p".repeat(256);
    let signed = SignedWorldDefinition::sign(exact_max, &key).unwrap();
    let encoded = signed.encode().unwrap();
    let decoded = SignedWorldDefinition::decode(&encoded).unwrap();
    decoded.verify().unwrap();
    assert_eq!(decoded.definition.presentation_profile.len(), 256);
}
