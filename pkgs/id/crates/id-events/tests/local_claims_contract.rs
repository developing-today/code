#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_events::local_claims::{FILE_NAME, LocalClaims, scope_prefix_error, split_scope_prefix};
use p2panda_core::Hash;
use tempfile::tempdir;

#[test]
fn scope_prefix_parsing_and_empty_local_error() {
    let (scope_local, rest_local) = split_scope_prefix("local:pinned");
    assert_eq!(rest_local, "pinned");
    let (scope_shared, rest_shared) = split_scope_prefix("featured");
    assert_eq!(rest_shared, "featured");
    assert_ne!(scope_local, scope_shared);

    assert!(scope_prefix_error("local:").is_some());
    assert!(scope_prefix_error("local:ok").is_none());
    assert!(scope_prefix_error("shared").is_none());
}

#[test]
fn local_claims_persist_and_clear_round_trip() {
    let dir = tempdir().expect("create tempdir");
    let author = [0x44u8; 32];
    let subject = Hash::digest(b"subject-note-1");

    let mut store = LocalClaims::open(dir.path()).expect("open local claims");
    assert!(store.path().ends_with(FILE_NAME));
    assert!(store.claims().is_empty());

    let id = store
        .set(&author, subject, "bookmark", Some("read-later"))
        .expect("set claim");
    assert_eq!(store.on_subject(&subject).len(), 1);
    assert_eq!(store.matching("bookmark", Some("read-later")).len(), 1);
    assert_eq!(store.on_subject(&subject)[0].id, id);

    // Reopen from disk and confirm persistence.
    let mut reopened = LocalClaims::open(dir.path()).expect("reopen local claims");
    assert_eq!(reopened.claims().len(), 1);

    let removed = reopened
        .clear(&author, subject, "bookmark")
        .expect("clear claim");
    assert_eq!(removed, 1);
    assert!(reopened.claims().is_empty());
}
