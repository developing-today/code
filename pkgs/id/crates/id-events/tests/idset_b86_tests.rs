#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::idset::{
    Entry, Excludes, IdsetError, MAX_ENTRIES, MAX_SCOPE_BYTES, RESCIND_KIND, VERSION, WRITER_KIND,
    WriterSet, is_rescind_kind, is_writer_kind,
};
use p2panda_core::Hash;

#[test]
fn derive_set_id_is_deterministic_and_kind_predicates_match() {
    let owner = [1u8; 32];
    let id_a = WriterSet::derive_set_id(&owner, "docs/default");
    let id_b = WriterSet::derive_set_id(&owner, "docs/default");
    let id_c = WriterSet::derive_set_id(&owner, "docs/other");
    assert_eq!(id_a, id_b);
    assert_ne!(id_a, id_c);

    assert!(is_writer_kind(WRITER_KIND));
    assert!(!is_writer_kind(RESCIND_KIND));
    assert!(is_rescind_kind(RESCIND_KIND));
    assert!(!is_rescind_kind(WRITER_KIND));
    assert_eq!(VERSION, 1);
    assert!(MAX_ENTRIES > 0);
    assert!(MAX_SCOPE_BYTES > 0);
}

#[test]
fn writer_set_check_accepts_valid_scoped_set_and_rejects_mismatched_set_id() {
    let owner = [2u8; 32];
    let peer = [3u8; 32];
    let scope = "world/notes".to_owned();
    let derived = WriterSet::derive_set_id(&owner, &scope);

    let valid = WriterSet {
        set_id: derived,
        version: VERSION,
        owner,
        scope: Some(scope.clone()),
        entries: vec![Entry::Key {
            author: peer,
            include_history: true,
        }],
        excludes: Excludes(Vec::new()),
    };
    assert!(valid.check().is_ok());

    let wrong_id = WriterSet {
        set_id: Hash::digest(b"wrong"),
        ..valid
    };
    assert!(matches!(wrong_id.check(), Err(IdsetError::Shape(_))));
}

#[test]
fn entry_include_history_and_duplicate_entry_rejection() {
    let owner = [4u8; 32];
    let member = [5u8; 32];
    let e_key = Entry::Key {
        author: member,
        include_history: true,
    };
    let e_pub = Entry::Public {
        include_history: false,
    };
    assert!(e_key.include_history());
    assert!(!e_pub.include_history());

    let dup_set = WriterSet {
        set_id: WriterSet::derive_set_id(&owner, "s"),
        version: VERSION,
        owner,
        scope: Some("s".to_owned()),
        entries: vec![e_key.clone(), e_key],
        excludes: Excludes(Vec::new()),
    };
    assert!(matches!(dup_set.check(), Err(IdsetError::Shape(_))));
}
