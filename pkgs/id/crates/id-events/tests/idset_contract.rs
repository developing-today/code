#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_events::idset::{
    Entry, Excludes, MAX_BODY_BYTES, MAX_ENTRIES, MAX_SCOPE_BYTES, RESCIND_KIND, Rescind, VERSION,
    WRITER_KIND, WriterSet, decode_rescind_body, decode_writer_body, encode_rescind_body,
    encode_writer_body, is_rescind_kind, is_writer_kind,
};

#[test]
fn idset_constants_and_kind_predicates() {
    assert_eq!(VERSION, 1);
    assert_eq!(MAX_BODY_BYTES, 1024 * 1024);
    assert_eq!(MAX_ENTRIES, 4096);
    assert_eq!(MAX_SCOPE_BYTES, 512);

    assert!(is_writer_kind(WRITER_KIND));
    assert!(!is_writer_kind(RESCIND_KIND));
    assert!(is_rescind_kind(RESCIND_KIND));
    assert!(!is_rescind_kind(WRITER_KIND));
}

#[test]
fn writer_set_derive_id_and_encode_decode_round_trip() {
    let owner = [0x11u8; 32];
    let member = [0x22u8; 32];
    let set_id = WriterSet::derive_set_id(&owner, "docs/spec");
    assert_eq!(set_id, WriterSet::derive_set_id(&owner, "docs/spec"));
    assert_ne!(set_id, WriterSet::derive_set_id(&owner, "docs/other"));

    let entry = Entry::Key {
        author: member,
        include_history: true,
    };
    assert!(entry.include_history());

    let set = WriterSet {
        set_id,
        version: VERSION,
        owner,
        scope: Some("docs/spec".to_owned()),
        entries: vec![entry],
        excludes: Excludes::default(),
    };
    set.check().expect("valid writer set");

    let encoded = encode_writer_body(&set).expect("encode writer set");
    let decoded = decode_writer_body(&encoded).expect("decode writer set");
    assert_eq!(decoded, set);
}

#[test]
fn rescind_encode_decode_round_trip() {
    let owner = [0x33u8; 32];
    let rescind = Rescind {
        set_id: WriterSet::derive_set_id(&owner, "reviewers"),
        from_version: 2,
        target: Entry::Public {
            include_history: false,
        },
        through: None,
    };
    assert!(!rescind.target.include_history());

    let encoded = encode_rescind_body(&rescind).expect("encode rescind");
    let decoded = decode_rescind_body(&encoded).expect("decode rescind");
    assert_eq!(decoded, rescind);
}
