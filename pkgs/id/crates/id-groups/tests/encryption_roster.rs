#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_groups::encryption::Roster;
use p2panda_core::cbor::encode_cbor;
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use p2panda_encryption::traits::GroupMembership;

fn vk(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

#[test]
fn roster_initial_create_add_remove_and_from_welcome() {
    let empty = Roster::initial_state();
    assert!(Roster::members(&empty).expect("members").is_empty());

    let a = vk(1);
    let b = vk(2);
    let c = vk(3);
    let op = Hash::from_bytes([9u8; 32]);

    let state = Roster::create(a, &[a, b]).expect("create");
    let state = Roster::add(state, a, c, op).expect("add");
    assert_eq!(
        Roster::members(&state).expect("members"),
        HashSet::from([a, b, c])
    );

    let welcomed = Roster::from_welcome(c, state.clone()).expect("from_welcome");
    assert_eq!(welcomed, state);

    let after_rm = Roster::remove(state, a, &b, op).expect("remove");
    assert_eq!(
        Roster::members(&after_rm).expect("after_rm"),
        HashSet::from([a, c])
    );
}

#[test]
fn roster_serializes_identically_regardless_of_insertion_order() {
    let a = vk(1);
    let b = vk(2);
    let c = vk(3);
    let op = Hash::from_bytes([7u8; 32]);

    let s1 = Roster::create(a, &[a, b, c]).expect("s1");
    let s2 = Roster::add(Roster::create(a, &[c, a]).expect("s2"), a, b, op).expect("s2 add");
    assert_eq!(
        encode_cbor(&s1).expect("cbor1"),
        encode_cbor(&s2).expect("cbor2")
    );
}
