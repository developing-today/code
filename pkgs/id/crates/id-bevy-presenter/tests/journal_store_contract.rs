#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{SystemTime, UNIX_EPOCH};

use id_bevy_presenter::journal_store::{JOURNAL_FORMAT, JournalStore};

#[test]
fn journal_store_creates_closes_and_reopens_cleanly() {
    assert_eq!(JOURNAL_FORMAT, 1);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("id-bevy-presenter-journal-{stamp}.jsonl"));

    let store = JournalStore::create(&path).unwrap();
    assert_eq!(store.path(), path.as_path());
    assert_eq!(store.head(), None);
    assert!(store.batches().is_empty());
    store.close().unwrap();

    let reopened = JournalStore::open(&path).unwrap();
    assert_eq!(reopened.head(), None);
    assert!(reopened.batches().is_empty());
    reopened.close().unwrap();

    let _ = std::fs::remove_file(&path);
}
