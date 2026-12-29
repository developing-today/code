#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::sanctions::{ListSource, ListVersion, SanctionsEntry};
use id_core::sanctions_store::{ListStoreError, ListVersionState, ListVersionStore, sign_list};

#[test]
fn save_and_load_round_trip_store_and_report_errors() {
    let dir = tempfile::tempdir().unwrap();
    let snap = dir.path().join("sanctions_store.json");

    assert!(matches!(
        ListVersionStore::load(&snap),
        Err(ListStoreError::Io(_))
    ));

    let key = SigningKey::from_bytes(&[13u8; 32]);
    let mut store = ListVersionStore::new();
    let mut list = ListVersion {
        id: String::from("op-list"),
        version: 1,
        source: ListSource::shipped(),
        effective_from: 10,
        effective_to: None,
        entries: vec![SanctionsEntry::Country {
            code: String::from("ZZ"),
        }],
        signature: String::new(),
    };
    list.signature = sign_list(&key, &list);
    store.stage(list).unwrap();
    store.validate("op-list", 1, &key.verifying_key()).unwrap();
    store.activate("op-list", 1, 20).unwrap();

    store.save(&snap).unwrap();
    let loaded = ListVersionStore::load(&snap).unwrap();
    assert_eq!(loaded, store);
    assert_eq!(
        loaded.state_of("op-list", 1),
        Some(ListVersionState::Activated)
    );

    let bad = dir.path().join("corrupt.json");
    std::fs::write(&bad, b"{not valid json").unwrap();
    assert!(matches!(
        ListVersionStore::load(&bad),
        Err(ListStoreError::Codec(_))
    ));
}
