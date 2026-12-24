#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_groups::encryption::ordering` (Refs #10192).

use id_groups::encryption::SCHEME_V1;
use id_groups::encryption::ordering::{MAX_PARENTS, Orderer, OrdererError};
use p2panda_core::SigningKey;

#[test]
fn orderer_max_parents_and_error_messages_are_well_formed() {
    assert_eq!(MAX_PARENTS, 32);
    let err = OrdererError::TooManyParents {
        count: MAX_PARENTS + 1,
        cap: MAX_PARENTS,
    };
    let msg = err.to_string();
    assert!(msg.contains("33"));
    assert!(msg.contains("32"));

    let enc = OrdererError::Encode("serialization failed".to_owned());
    assert!(enc.to_string().contains("serialization failed"));
}

#[test]
fn orderer_init_builds_serializable_initial_state() {
    let vk = SigningKey::from_bytes(&[7u8; 32]).verifying_key();
    let state = Orderer::init(vk, SCHEME_V1);
    let encoded = serde_json::to_string(&state).expect("OrdererState serializes");
    assert!(!encoded.is_empty());
}

#[test]
fn orderer_init_is_repeatable_for_same_key_and_scheme() {
    let vk = SigningKey::from_bytes(&[7u8; 32]).verifying_key();
    let a = serde_json::to_string(&Orderer::init(vk, SCHEME_V1)).expect("ser a");
    let b = serde_json::to_string(&Orderer::init(vk, SCHEME_V1)).expect("ser b");
    assert_eq!(a, b);
}
