#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_groups::encryption::DeviceSets;
use id_groups::groups::{GroupView, Policy, Role};

#[test]
fn device_sets_defaults_to_member_key_and_expands_overrides() {
    let alice = [1u8; 32];
    let bob = [2u8; 32];
    let carol = [3u8; 32];
    let alice_d1 = [11u8; 32];
    let alice_d2 = [12u8; 32];

    let mut sets = DeviceSets::new();
    assert_eq!(sets.devices_of(&alice), BTreeSet::from([alice]));

    sets.insert(alice, BTreeSet::from([alice_d1, alice_d2]));
    sets.insert(bob, BTreeSet::new());

    assert_eq!(
        sets.devices_of(&alice),
        BTreeSet::from([alice_d1, alice_d2])
    );
    assert!(sets.devices_of(&bob).is_empty());
    assert_eq!(sets.devices_of(&carol), BTreeSet::from([carol]));

    let view = GroupView {
        policy: Policy::default(),
        members: [
            (alice, Role::Admin),
            (bob, Role::Write),
            (carol, Role::Read),
        ]
        .into_iter()
        .collect(),
        friendship: None,
        present: BTreeSet::new(),
        dissolved_by: None,
    };
    assert_eq!(
        sets.expand(&view),
        BTreeSet::from([alice_d1, alice_d2, carol])
    );
}
