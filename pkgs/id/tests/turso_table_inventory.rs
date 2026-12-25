//! Match the hosted row catalogue to the native event store's actual tables.
//! This does not exercise ingest or make a live Turso request.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id::event_store::EventStore;
use id::waiting::WaitingLimits;
use id_store::event_types::FILE_NAME;
use id_store::turso::{STORE_TABLES, TableKind};
use redb::{Database, MultimapTableHandle as _, ReadableDatabase as _, TableHandle as _};

#[test]
fn turso_catalogue_matches_fresh_native_event_store() {
    let directory = tempfile::tempdir().expect("isolated fixture location");
    let store = EventStore::open(directory.path(), WaitingLimits::default(), 0)
        .expect("initialize the native schema with the normal store entry point");
    drop(store);
    let native = Database::open(directory.path().join(FILE_NAME))
        .expect("reopen the freshly initialized store");
    let read = native.begin_read().expect("inspect tables");
    let single = read
        .list_tables()
        .expect("list the native single-value tables")
        .map(|table| (table.name().to_owned(), TableKind::Single));
    let multi = read
        .list_multimap_tables()
        .expect("list the native multimap tables")
        .map(|table| (table.name().to_owned(), TableKind::Multi));
    let mut native_tables: Vec<_> = single.chain(multi).collect();
    native_tables.sort_unstable_by(|a, b| a.0.cmp(&b.0));

    let mut turso_tables: Vec<_> = STORE_TABLES
        .iter()
        .map(|table| (table.name.to_owned(), table.kind))
        .collect();
    turso_tables.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    assert!(!native_tables.is_empty());
    assert_eq!(
        native_tables, turso_tables,
        "an added, removed, renamed or retyped native table needs an explicit row mapping"
    );
}
