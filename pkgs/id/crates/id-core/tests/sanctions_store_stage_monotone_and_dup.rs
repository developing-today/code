#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::sanctions::{ListSource, ListVersion};
use id_core::sanctions_store::{ListStoreError, ListVersionState, ListVersionStore};

fn raw_list(version: u64) -> ListVersion {
    ListVersion {
        id: String::from("op-list"),
        version,
        source: ListSource::shipped(),
        effective_from: version * 100,
        effective_to: None,
        entries: vec![],
        signature: String::new(),
    }
}

#[test]
fn stage_records_staged_and_rejects_duplicates_and_regressions() {
    let mut store = ListVersionStore::new();
    store.stage(raw_list(2)).unwrap();
    assert_eq!(store.state_of("op-list", 2), Some(ListVersionState::Staged));
    assert!(store.active_version("op-list", 500).is_none());

    assert_eq!(
        store.stage(raw_list(2)),
        Err(ListStoreError::DuplicateVersion {
            id: String::from("op-list"),
            version: 2,
        })
    );
    assert_eq!(
        store.stage(raw_list(1)),
        Err(ListStoreError::NonMonotoneVersion {
            id: String::from("op-list"),
            version: 1,
            highest: 2,
        })
    );

    store.stage(raw_list(3)).unwrap();
    assert_eq!(store.state_of("op-list", 3), Some(ListVersionState::Staged));
}
