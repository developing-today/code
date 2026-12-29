#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::sanctions::{ListSource, ListVersion, SanctionsEntry};
use id_core::sanctions_store::{ListStoreError, ListVersionState, ListVersionStore, sign_list};

#[test]
fn validate_rejects_empty_and_duplicate_entry_keys() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let vk = key.verifying_key();
    let mut store = ListVersionStore::new();

    let mut empty_key_list = ListVersion {
        id: String::from("op-list"),
        version: 1,
        source: ListSource::shipped(),
        effective_from: 0,
        effective_to: None,
        entries: vec![SanctionsEntry::Country {
            code: String::new(),
        }],
        signature: String::new(),
    };
    empty_key_list.signature = sign_list(&key, &empty_key_list);
    store.stage(empty_key_list).unwrap();
    assert!(matches!(
        store.validate("op-list", 1, &vk),
        Err(ListStoreError::Schema { version: 1, .. })
    ));
    assert_eq!(store.state_of("op-list", 1), Some(ListVersionState::Staged));

    let mut dup_key_list = ListVersion {
        id: String::from("op-list"),
        version: 2,
        source: ListSource::shipped(),
        effective_from: 10,
        effective_to: None,
        entries: vec![
            SanctionsEntry::Country {
                code: String::from("ZZ"),
            },
            SanctionsEntry::Country {
                code: String::from("ZZ"),
            },
        ],
        signature: String::new(),
    };
    dup_key_list.signature = sign_list(&key, &dup_key_list);
    store.stage(dup_key_list).unwrap();
    assert!(matches!(
        store.validate("op-list", 2, &vk),
        Err(ListStoreError::Schema { version: 2, .. })
    ));
    assert_eq!(store.state_of("op-list", 2), Some(ListVersionState::Staged));
}
