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
fn petnames_journal_persists_mutations_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("petnames.jsonl");
    let empty: [(&str, &str); 0] = [];

    {
        let mut store = Petnames::open(&path).unwrap();
        assert_eq!(store.get("o", "a"), None);
        store.set("o", "a", "Alice", empty).unwrap();
        store.set("o", "b", "Bob", empty).unwrap();
        store.rename("o", "a", "Alicia", empty).unwrap();
        store.remove("o", "b").unwrap();
    }

    let reopened = Petnames::open(&path).unwrap();
    assert_eq!(reopened.get("o", "a"), Some("Alicia"));
    assert_eq!(reopened.get("o", "b"), None);
}
