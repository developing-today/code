#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::journal_batch`.
//!
//! Covers batch chunk-size bounds, empty-batch acceptance, small-order
//! weak public key rejection in `validate_ed25519_public_key` and
//! `verify_ed25519_batch`, and deterministic first-failing-index reporting.

use id_core::graph::journal::JournalError;
use id_core::graph::journal_batch::{
    BatchVerifyFailure, BatchVerifyFailureKind, DEFAULT_ED25519_BATCH_SIZE, Ed25519BatchItem,
    MAX_ED25519_BATCH_SIZE, MIN_ED25519_BATCH_SIZE, validate_ed25519_public_key,
    verify_ed25519_batch, verify_ed25519_batch_with_chunk_size,
};

// Known Ed25519 small-order torsion points:
// identity point (y = 1, order 1) and (y = 0, order 4).
const IDENTITY_POINT: [u8; 32] = [
    1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
const ORDER_FOUR_POINT: [u8; 32] = [0; 32];
const NON_CANONICAL_BYTES: [u8; 32] = [0xFF; 32];

#[test]
fn spec_table_batch_constants_and_empty_slices() {
    assert_eq!(MIN_ED25519_BATCH_SIZE, 1);
    assert_eq!(DEFAULT_ED25519_BATCH_SIZE, 128);
    assert_eq!(MAX_ED25519_BATCH_SIZE, 256);

    assert_eq!(verify_ed25519_batch(&[]), Ok(()));
    assert_eq!(verify_ed25519_batch_with_chunk_size(&[], 0), Ok(()));
    assert_eq!(verify_ed25519_batch_with_chunk_size(&[], 10_000), Ok(()));
}

#[test]
fn spec_table_validate_public_key_rejects_weak_and_invalid_keys() {
    let weak_cases = [
        ("identity_point", &IDENTITY_POINT),
        ("order_four_point", &ORDER_FOUR_POINT),
    ];
    for (name, key) in weak_cases {
        let err = validate_ed25519_public_key(key, "witness_key").unwrap_err();
        assert!(
            matches!(
                err,
                JournalError::WeakKey {
                    field: "witness_key"
                }
            ),
            "case {name}: got {err:?}"
        );
    }

    let invalid_err = validate_ed25519_public_key(&NON_CANONICAL_BYTES, "writer_key").unwrap_err();
    assert!(matches!(
        invalid_err,
        JournalError::InvalidField {
            field: "writer_key",
            ..
        }
    ));
}

#[test]
fn spec_table_batch_verify_reports_exact_failure_kind_and_index() {
    let dummy_sig = [0xFF; 64];
    let msg = b"journal-entry-preimage";

    let weak_item = Ed25519BatchItem {
        message: msg,
        signature: &dummy_sig,
        public_key: &IDENTITY_POINT,
    };
    assert_eq!(
        verify_ed25519_batch(&[weak_item]),
        Err(BatchVerifyFailure {
            index: 0,
            kind: BatchVerifyFailureKind::WeakKey,
        })
    );

    let bad_key_item = Ed25519BatchItem {
        message: msg,
        signature: &dummy_sig,
        public_key: &NON_CANONICAL_BYTES,
    };
    assert_eq!(
        verify_ed25519_batch(&[bad_key_item]),
        Err(BatchVerifyFailure {
            index: 0,
            kind: BatchVerifyFailureKind::BadKey,
        })
    );
}
