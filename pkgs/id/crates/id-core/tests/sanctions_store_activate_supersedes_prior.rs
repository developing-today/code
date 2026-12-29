#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::sanctions::{ListSource, ListVersion};
use id_core::sanctions_store::{ListVersionState, ListVersionStore, sign_list};

fn signed(key: &SigningKey, version: u64, effective_from: u64) -> ListVersion {
    let mut list = ListVersion {
        id: String::from("op-list"),
        version,
        source: ListSource::shipped(),
        effective_from,
        effective_to: None,
        entries: vec![],
        signature: String::new(),
    };
    list.signature = sign_list(key, &list);
    list
}

#[test]
fn activating_v2_supersedes_v1_and_hands_over_at_effective_from() {
    let key = SigningKey::from_bytes(&[5u8; 32]);
    let vk = key.verifying_key();
    let mut store = ListVersionStore::new();

    store.stage(signed(&key, 1, 100)).unwrap();
    store.validate("op-list", 1, &vk).unwrap();
    store.activate("op-list", 1, 100).unwrap();
    assert_eq!(
        store.state_of("op-list", 1),
        Some(ListVersionState::Activated)
    );

    store.stage(signed(&key, 2, 500)).unwrap();
    store.validate("op-list", 2, &vk).unwrap();
    store.activate("op-list", 2, 400).unwrap();

    assert_eq!(
        store.state_of("op-list", 1),
        Some(ListVersionState::Superseded)
    );
    assert_eq!(
        store.state_of("op-list", 2),
        Some(ListVersionState::Activated)
    );
    assert_eq!(store.version("op-list", 1).unwrap().effective_to, Some(500));

    assert_eq!(store.active_version("op-list", 499).unwrap().version, 1);
    assert_eq!(store.active_version("op-list", 500).unwrap().version, 2);
}
