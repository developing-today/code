//! Integration contract tests for `id_store::chain` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::chain::{ChainError, ChainExt, DOMAIN_TAG, MAX_AFTER, MAX_KIND_BYTES, decode, sign};
use p2panda_core::{Hash, SigningKey};

fn empty_ext(kind: &str) -> ChainExt {
    ChainExt {
        kind: kind.to_owned(),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

#[test]
fn chain_constants_and_validation_errors() {
    assert_eq!(DOMAIN_TAG, "id.events.v1");
    assert_eq!(MAX_AFTER, 32);
    assert_eq!(MAX_KIND_BYTES, 64);

    assert!(matches!(
        empty_ext("").validate().unwrap_err(),
        ChainError::KindLength(0)
    ));
    let long_kind = "k".repeat(MAX_KIND_BYTES + 1);
    assert!(matches!(
        empty_ext(&long_kind).validate().unwrap_err(),
        ChainError::KindLength(_)
    ));

    let mut dup = empty_ext("custom.event");
    let h = Hash::digest(b"same");
    dup.after = vec![h, h];
    assert!(matches!(
        dup.validate().unwrap_err(),
        ChainError::DuplicateAfter
    ));

    let mut too_many = empty_ext("custom.event");
    too_many.after = (0..=MAX_AFTER).map(|i| Hash::digest(i.to_le_bytes())).collect();
    assert!(matches!(
        too_many.validate().unwrap_err(),
        ChainError::TooManyAfter(_)
    ));
}

#[test]
fn sign_and_decode_genesis_event_roundtrip() {
    let key = SigningKey::from_bytes(&[0x11u8; 32]);
    let ext = empty_ext("custom.batch78");
    ext.validate().unwrap();

    let event = sign(&key, 0, None, Some(b"payload-b78"), ext.clone()).unwrap();
    let decoded = decode(&event.bytes).unwrap();
    assert_eq!(decoded.id, event.id);
    assert_eq!(decoded.header.extensions, Some(ext));
    assert!(decode(b"not-cbor").is_err());
}
