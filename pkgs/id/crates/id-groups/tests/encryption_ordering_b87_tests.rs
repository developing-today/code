#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_groups::encryption::ordering::MAX_PARENTS;
use id_groups::encryption::{Orderer, SCHEME_V1};
use p2panda_core::SigningKey;

#[test]
fn orderer_init_starts_with_empty_parents_and_waiting_queue() {
    assert_eq!(MAX_PARENTS, 32);
    let key = SigningKey::from_bytes(&[7u8; 32]).verifying_key();
    let state = Orderer::init(key, SCHEME_V1);

    assert_eq!(state.parent_count(), 0);
    assert!(state.parent_list().is_empty());
    assert!(state.waiting().is_empty());
}

#[test]
fn orderer_begin_merge_is_idempotent_on_fresh_state() {
    let key = SigningKey::from_bytes(&[8u8; 32]).verifying_key();
    let mut state = Orderer::init(key, SCHEME_V1);

    state.begin_merge();
    assert_eq!(state.parent_count(), 0);
    assert!(state.parent_list().is_empty());
    assert!(state.waiting().is_empty());
}

#[test]
fn orderer_state_roundtrips_via_serde_json() {
    let key = SigningKey::from_bytes(&[9u8; 32]).verifying_key();
    let state = Orderer::init(key, SCHEME_V1);

    let encoded = serde_json::to_string(&state).unwrap();
    let decoded: id_groups::encryption::ordering::OrdererState =
        serde_json::from_str(&encoded).unwrap();
    assert_eq!(serde_json::to_string(&decoded).unwrap(), encoded);
}
