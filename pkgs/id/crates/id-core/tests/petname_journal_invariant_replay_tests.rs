#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::petname::Petnames;

#[test]
fn open_rejects_unnormalized_or_conflicting_journal_records() {
    let dir = tempfile::tempdir().unwrap();

    let p_unnorm = dir.path().join("unnorm.jsonl");
    std::fs::write(
        &p_unnorm,
        "{\"op\":\"set\",\"owner\":\"o\",\"account\":\"a\",\"name\":\" Alice \"}\n",
    )
    .unwrap();
    assert!(Petnames::open(&p_unnorm).is_err());

    let p_fold = dir.path().join("fold.jsonl");
    std::fs::write(
        &p_fold,
        concat!(
            "{\"op\":\"set\",\"owner\":\"o\",\"account\":\"a\",\"name\":\"Alice\"}\n",
            "{\"op\":\"set\",\"owner\":\"o\",\"account\":\"b\",\"name\":\"alice\"}\n"
        ),
    )
    .unwrap();
    assert!(Petnames::open(&p_fold).is_err());

    let p_skel = dir.path().join("skel.jsonl");
    std::fs::write(
        &p_skel,
        concat!(
            "{\"op\":\"set\",\"owner\":\"o\",\"account\":\"a\",\"name\":\"PayPal\"}\n",
            "{\"op\":\"set\",\"owner\":\"o\",\"account\":\"b\",\"name\":\"PayPa1\"}\n"
        ),
    )
    .unwrap();
    assert!(Petnames::open(&p_skel).is_err());
}
