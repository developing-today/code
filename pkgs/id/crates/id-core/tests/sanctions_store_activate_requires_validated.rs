#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::sanctions::{ListSource, ListVersion};
use id_core::sanctions_store::{ListStoreError, ListVersionState, ListVersionStore};

#[test]
fn activate_refuses_staged_and_missing_versions() {
    let mut store = ListVersionStore::new();
    assert_eq!(
        store.activate("missing", 1, 100),
        Err(ListStoreError::UnknownList {
            id: String::from("missing"),
        })
    );

    store
        .stage(ListVersion {
            id: String::from("op-list"),
            version: 1,
            source: ListSource::shipped(),
            effective_from: 0,
            effective_to: None,
            entries: vec![],
            signature: String::new(),
        })
        .unwrap();

    assert_eq!(
        store.activate("op-list", 99, 100),
        Err(ListStoreError::UnknownVersion {
            id: String::from("op-list"),
            version: 99,
        })
    );
    assert_eq!(
        store.activate("op-list", 1, 100),
        Err(ListStoreError::WrongState {
            id: String::from("op-list"),
            version: 1,
            expected: ListVersionState::Validated,
            actual: ListVersionState::Staged,
        })
    );
}
