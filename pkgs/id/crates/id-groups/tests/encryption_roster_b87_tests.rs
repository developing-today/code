#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_groups::encryption::{
    DATASCHEME, MAX_HELD_BYTES, MAX_HELD_MESSAGES, Roster, SCHEME_V1,
};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use p2panda_encryption::traits::GroupMembership;

fn vkey(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

#[test]
fn roster_initial_state_and_scheme_constants() {
    assert_eq!(DATASCHEME, "datascheme");
    assert_eq!(SCHEME_V1, 1);
    assert_eq!(MAX_HELD_MESSAGES, 1024);
    assert_eq!(MAX_HELD_BYTES, 16 * 1024 * 1024);

    let empty = Roster::initial_state();
    assert!(Roster::members(&empty).unwrap().is_empty());
}

#[test]
fn roster_create_add_remove_and_welcome_preserve_membership() {
    let alice = vkey(1);
    let bob = vkey(2);
    let carol = vkey(3);
    let op_add = Hash::digest(b"op-add-b87");
    let op_rem = Hash::digest(b"op-rem-b87");

    let state = Roster::create(alice, &[alice, bob]).unwrap();
    let state = Roster::add(state, alice, carol, op_add).unwrap();
    let members = Roster::members(&state).unwrap();
    assert_eq!(members.len(), 3);
    assert!(members.contains(&carol));

    let welcomed = Roster::from_welcome(carol, state.clone()).unwrap();
    assert_eq!(welcomed, state);

    let after_remove = Roster::remove(state, alice, &bob, op_rem).unwrap();
    let remaining = Roster::members(&after_remove).unwrap();
    assert_eq!(remaining.len(), 2);
    assert!(!remaining.contains(&bob));
}

#[test]
fn roster_state_serializes_canonically_regardless_of_insertion_order() {
    let a = vkey(10);
    let b = vkey(20);
    let s1 = Roster::create(a, &[a, b]).unwrap();
    let s2 = Roster::create(b, &[b, a]).unwrap();

    assert_eq!(s1, s2);
    assert_eq!(
        serde_json::to_string(&s1).unwrap(),
        serde_json::to_string(&s2).unwrap()
    );
}
