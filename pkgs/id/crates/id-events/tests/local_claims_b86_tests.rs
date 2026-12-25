#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::local_claims::{FILE_NAME, LocalClaims};
use p2panda_core::Hash;

#[test]
fn set_reopen_on_subject_and_matching_round_trip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let author = [7u8; 32];
    let subject_a = Hash::digest(b"subject-a");
    let subject_b = Hash::digest(b"subject-b");

    {
        let mut store = LocalClaims::open(dir.path()).expect("open claims");
        assert!(store.path().ends_with(FILE_NAME));
        store
            .set(&author, subject_a, "status", Some("reviewed"))
            .expect("set status");
        store
            .set(&author, subject_b, "pinned", None)
            .expect("set pinned");
        assert_eq!(store.claims().len(), 2);
    }

    let reopened = LocalClaims::open(dir.path()).expect("reopen claims");
    assert_eq!(reopened.claims().len(), 2);
    assert_eq!(reopened.on_subject(&subject_a).len(), 1);
    assert_eq!(reopened.matching("status", Some("reviewed")).len(), 1);
    assert_eq!(reopened.matching("status", Some("other")).len(), 0);
}

#[test]
fn clear_removes_matching_claim_and_persists_removal() {
    let dir = tempfile::tempdir().expect("tempdir");
    let author = [8u8; 32];
    let subject = Hash::digest(b"subject-clear");

    let mut store = LocalClaims::open(dir.path()).unwrap();
    store.set(&author, subject, "tag", Some("v1")).unwrap();
    assert_eq!(store.claims().len(), 1);

    let removed = store.clear(&author, subject, "tag").expect("clear claim");
    assert_eq!(removed, 1);
    assert!(store.claims().is_empty());

    let reopened = LocalClaims::open(dir.path()).unwrap();
    assert!(reopened.claims().is_empty());
}

#[test]
fn set_rejects_empty_claim_name() {
    let dir = tempfile::tempdir().expect("tempdir");
    let author = [9u8; 32];
    let subject = Hash::digest(b"subject-bad");

    let mut store = LocalClaims::open(dir.path()).unwrap();
    assert!(store.set(&author, subject, "", None).is_err());
}
