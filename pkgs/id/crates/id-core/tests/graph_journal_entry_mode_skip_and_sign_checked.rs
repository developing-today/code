#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    JournalEntry, JournalError, JournalMode, JournalPayload, WriterSetSpec, expected_skip_target,
    open_entry,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

#[test]
fn expected_skip_target_has_power_of_two_strides() {
    assert_eq!(expected_skip_target(0), None);
    assert_eq!(expected_skip_target(1), None);
    assert_eq!(expected_skip_target(2), None);
    for seq in 3..=64u64 {
        let target = expected_skip_target(seq).unwrap();
        assert!(target < seq);
        let stride = seq - target;
        assert!(stride >= 2 && stride.is_power_of_two());
    }
}

#[test]
fn journal_entry_mode_validation_roundtrip_and_sign_checked() {
    let writer_key = SigningKey::from_bytes(&[31u8; 32]);
    let rogue_key = SigningKey::from_bytes(&[32u8; 32]);
    let writer_pk = writer_key.verifying_key().to_bytes();
    let writer_set = WriterSetSpec {
        epoch: 0,
        writers: std::iter::once(writer_pk).collect(),
    };
    let journal_id = EnvelopeId::from_content_id(raw_content_id(b"genesis-1"));
    let other_id = EnvelopeId::from_content_id(raw_content_id(b"entry-0"));
    let payload = JournalPayload::InlineCbor(encode_canonical(&Value::UInt(1)).unwrap());

    // seq == 0 refused
    let zero_seq = JournalEntry {
        journal_id,
        seq: 0,
        prev: vec![journal_id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: payload.clone(),
    };
    assert!(matches!(
        zero_seq.validate(),
        Err(JournalError::InvalidField { field: "seq", .. })
    ));

    // StrictChain seq == 1 must point to journal_id
    let bad_prev = JournalEntry {
        journal_id,
        seq: 1,
        prev: vec![other_id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: payload.clone(),
    };
    assert!(matches!(
        bad_prev.validate_for_mode(JournalMode::StrictChain),
        Err(JournalError::InvalidField { field: "prev", .. })
    ));

    let valid = JournalEntry {
        journal_id,
        seq: 1,
        prev: vec![journal_id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload,
    };
    let bytes = valid.payload_bytes().unwrap();
    assert_eq!(JournalEntry::from_payload(&bytes).unwrap(), valid);

    // Unauthorized signer refused by sign_checked
    assert!(matches!(
        valid.sign_checked(
            LogicalGraphId::new([1u8; 32]),
            "ctx",
            "rogue",
            &rogue_key,
            JournalMode::StrictChain,
            &writer_set,
        ),
        Err(JournalError::UnauthorizedSigner)
    ));

    // Epoch mismatch refused by sign_checked
    let mut wrong_epoch = valid.clone();
    wrong_epoch.writer_set_epoch = 1;
    assert!(matches!(
        wrong_epoch.sign_checked(
            LogicalGraphId::new([1u8; 32]),
            "ctx",
            "writer",
            &writer_key,
            JournalMode::StrictChain,
            &writer_set,
        ),
        Err(JournalError::InvalidField {
            field: "writer_set_epoch",
            ..
        })
    ));

    let opened = valid
        .sign_checked(
            LogicalGraphId::new([1u8; 32]),
            "ctx",
            "writer",
            &writer_key,
            JournalMode::StrictChain,
            &writer_set,
        )
        .unwrap();
    assert_eq!(opened.signer_key(), &writer_pk);
    let reopened = open_entry(opened.envelope, &ProfileDispatch::default()).unwrap();
    assert_eq!(reopened.id, opened.id);
}
