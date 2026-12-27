//! Defensive offline-replay canonical CBOR codec verification tests for
//! `id_core::graph::journal_reconcile::codec`.
//!
//! Locks closed text-keyed CBOR maps, rejection of unknown fields, rejection of
//! explicit CBOR `null` for omitted optional fields, non-text map key rejection,
//! fixed-width digest/key byte enforcement, trailing-byte rejection, and
//! deterministic canonical round-trips.
//!
//! Refs #4404.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::journal_reconcile::{
    ArchivedBranchReceipt, ForkBranchSelector, ForkResolutionPolicy,
    JOURNAL_RECONCILE_WIRE_VERSION, ReconcileError, WriterKeyFence,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(37).wrapping_add(19);
    bytes[1] = seed;
    bytes[31] = seed ^ 0xA5;
    SigningKey::from_bytes(&bytes)
}

fn env_id(byte: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [byte; DIGEST_BYTES]))
}

#[test]
fn writer_key_fence_closed_cbor_rejects_unknown_fields_wrong_lengths_and_zero_scope() {
    let signer = key_from_seed(7);
    let fence = WriterKeyFence {
        journal_id: env_id(0x11),
        scope_digest: [0x22; DIGEST_BYTES],
        fenced_writer_key: signer.verifying_key().to_bytes(),
        fenced_after_seq: 42,
    };

    let cbor = fence.to_canonical_cbor().unwrap();
    let decoded = WriterKeyFence::decode_canonical(&cbor).unwrap();
    assert_eq!(decoded, fence);
    assert_eq!(decoded.to_canonical_cbor().unwrap(), cbor);

    // Unknown field must fail closed with `ReconcileError::UnknownField`.
    let Value::Map(mut pairs) = decode_canonical(&cbor).unwrap() else {
        panic!("expected canonical CBOR map");
    };
    pairs.push((Value::Text("extra_field".to_owned()), Value::UInt(1)));
    let extra_bytes = encode_canonical(&Value::Map(pairs)).unwrap();
    assert!(matches!(
        WriterKeyFence::decode_canonical(&extra_bytes),
        Err(ReconcileError::UnknownField { .. })
    ));

    // Truncated 31-byte `fenced_writer_key` must fail closed.
    let Value::Map(mut short_pairs) = decode_canonical(&cbor).unwrap() else {
        panic!("expected canonical CBOR map");
    };
    for (k, v) in &mut short_pairs {
        if matches!(k, Value::Text(s) if s == "fenced_writer_key") {
            *v = Value::Bytes(vec![0xAB; 31]);
        }
    }
    let short_bytes = encode_canonical(&Value::Map(short_pairs)).unwrap();
    assert!(matches!(
        WriterKeyFence::decode_canonical(&short_bytes),
        Err(ReconcileError::InvalidField { field: "fenced_writer_key", .. })
    ));

    // All-zero `scope_digest` must fail closed.
    let Value::Map(mut zero_scope) = decode_canonical(&cbor).unwrap() else {
        panic!("expected canonical CBOR map");
    };
    for (k, v) in &mut zero_scope {
        if matches!(k, Value::Text(s) if s == "scope_digest") {
            *v = Value::Bytes(vec![0u8; DIGEST_BYTES]);
        }
    }
    let zero_scope_bytes = encode_canonical(&Value::Map(zero_scope)).unwrap();
    assert!(matches!(
        WriterKeyFence::decode_canonical(&zero_scope_bytes),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));
}

#[test]
fn archived_branch_receipt_rejects_explicit_null_optional_duplicate_ids_and_bad_version() {
    let receipt = ArchivedBranchReceipt {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id: env_id(0x31),
        fork_proof_digest: [0x32; DIGEST_BYTES],
        archived_branch: ForkBranchSelector::BranchB,
        archived_entry_ids: vec![env_id(0x33), env_id(0x34)],
        archived_branch_digest: [0x35; DIGEST_BYTES],
        archive_blob_ref: None,
    };

    let cbor = receipt.to_canonical_cbor().unwrap();
    let decoded = ArchivedBranchReceipt::decode_canonical(&cbor).unwrap();
    assert_eq!(decoded, receipt);

    // Explicit CBOR `null` for omitted optional `archive_blob_ref` MUST fail closed.
    let Value::Map(mut with_null) = decode_canonical(&cbor).unwrap() else {
        panic!("expected canonical CBOR map");
    };
    with_null.push((Value::Text("archive_blob_ref".to_owned()), Value::Null));
    let null_bytes = encode_canonical(&Value::Map(with_null)).unwrap();
    assert!(matches!(
        ArchivedBranchReceipt::decode_canonical(&null_bytes),
        Err(ReconcileError::InvalidField { field: "archive_blob_ref", .. })
    ));

    // Unsupported wire version must fail closed.
    let Value::Map(mut bad_ver) = decode_canonical(&cbor).unwrap() else {
        panic!("expected canonical CBOR map");
    };
    for (k, v) in &mut bad_ver {
        if matches!(k, Value::Text(s) if s == "v") {
            *v = Value::UInt(JOURNAL_RECONCILE_WIRE_VERSION + 99);
        }
    }
    let bad_ver_bytes = encode_canonical(&Value::Map(bad_ver)).unwrap();
    assert!(matches!(
        ArchivedBranchReceipt::decode_canonical(&bad_ver_bytes),
        Err(ReconcileError::UnsupportedVersion { .. })
    ));

    // Duplicate entry ID in `archived_entry_ids` must fail closed.
    let dup_receipt = ArchivedBranchReceipt {
        archived_entry_ids: vec![env_id(0x33), env_id(0x33)],
        ..receipt
    };
    assert!(dup_receipt.validate().is_err());
    assert!(dup_receipt.to_canonical_cbor().is_err());
}

#[test]
fn fork_resolution_policy_closed_cbor_rejects_non_text_keys_and_trailing_bytes() {
    let op1 = key_from_seed(41);
    let op2 = key_from_seed(42);
    let policy = ForkResolutionPolicy::operator_quorum(
        2,
        BTreeSet::from([
            op1.verifying_key().to_bytes(),
            op2.verifying_key().to_bytes(),
        ]),
    )
    .unwrap();

    let cbor = policy.to_canonical_cbor().unwrap();
    let decoded = ForkResolutionPolicy::decode_canonical(&cbor).unwrap();
    assert_eq!(decoded, policy);

    // Appending trailing garbage byte must fail strict canonical CBOR decoding.
    let mut trailing = cbor.clone();
    trailing.push(0x00);
    assert!(matches!(
        ForkResolutionPolicy::decode_canonical(&trailing),
        Err(ReconcileError::Cbor(_))
    ));

    // Non-text integer map key must fail closed.
    let non_text_map = encode_canonical(&Value::Map(vec![(
        Value::UInt(1),
        Value::Text("bad".to_owned()),
    )]))
    .unwrap();
    assert!(matches!(
        ForkResolutionPolicy::decode_canonical(&non_text_map),
        Err(ReconcileError::InvalidField {{ field: "map_key", .. }})
    ));
}
