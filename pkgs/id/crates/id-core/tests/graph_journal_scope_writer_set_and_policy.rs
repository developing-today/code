#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    JournalCheckpointPolicy, JournalError, JournalMode, JournalPayload, MAX_INLINE_PAYLOAD_BYTES,
    WriterSetSpec,
};
use id_core::signed_envelope::EnvelopeId;

#[test]
fn writer_set_validates_strict_chain_vs_causal_dag_and_contains() {
    let k1 = SigningKey::from_bytes(&[1u8; 32])
        .verifying_key()
        .to_bytes();
    let k2 = SigningKey::from_bytes(&[2u8; 32])
        .verifying_key()
        .to_bytes();

    let empty = WriterSetSpec {
        epoch: 0,
        writers: BTreeSet::new(),
    };
    assert!(matches!(
        empty.validate(JournalMode::StrictChain),
        Err(JournalError::InvalidField {
            field: "writer_set.writers",
            ..
        })
    ));

    let one = WriterSetSpec {
        epoch: 0,
        writers: std::iter::once(k1).collect(),
    };
    assert!(one.validate(JournalMode::StrictChain).is_ok());
    assert!(one.validate(JournalMode::CausalDag).is_ok());
    assert!(one.contains(&k1));
    assert!(!one.contains(&k2));

    let two = WriterSetSpec {
        epoch: 0,
        writers: [k1, k2].into_iter().collect(),
    };
    assert!(matches!(
        two.validate(JournalMode::StrictChain),
        Err(JournalError::InvalidField {
            field: "writer_set.writers",
            ..
        })
    ));
    assert!(two.validate(JournalMode::CausalDag).is_ok());
}

#[test]
fn checkpoint_policy_and_payload_validation_enforce_bounds() {
    let w1 = SigningKey::from_bytes(&[3u8; 32])
        .verifying_key()
        .to_bytes();

    let zero_cadence = JournalCheckpointPolicy {
        max_entries: 0,
        quorum_m: 1,
        witness_keys: std::iter::once(w1).collect(),
    };
    assert!(matches!(
        zero_cadence.validate(),
        Err(JournalError::InvalidField {
            field: "checkpoint_policy.max_entries",
            ..
        })
    ));

    let bad_quorum = JournalCheckpointPolicy {
        max_entries: 16,
        quorum_m: 2,
        witness_keys: std::iter::once(w1).collect(),
    };
    assert!(matches!(
        bad_quorum.validate(),
        Err(JournalError::InvalidField {
            field: "checkpoint_policy.quorum_m",
            ..
        })
    ));

    let good_policy = JournalCheckpointPolicy {
        max_entries: 16,
        quorum_m: 1,
        witness_keys: std::iter::once(w1).collect(),
    };
    assert!(good_policy.validate().is_ok());

    let cbor = encode_canonical(&Value::Text("ok".to_owned())).unwrap();
    assert!(JournalPayload::InlineCbor(cbor).validate().is_ok());

    let oversized = vec![0u8; MAX_INLINE_PAYLOAD_BYTES + 1];
    assert!(matches!(
        JournalPayload::InlineCbor(oversized).validate(),
        Err(JournalError::PayloadTooLarge { max, .. }) if max == MAX_INLINE_PAYLOAD_BYTES
    ));

    let blob_ref = EnvelopeId::from_content_id(raw_content_id(b"blob"));
    assert!(JournalPayload::BlobRef(blob_ref).validate().is_ok());
}
