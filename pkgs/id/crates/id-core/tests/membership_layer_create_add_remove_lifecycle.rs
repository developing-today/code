#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::{AuthId, CausalEvent, Membership, Outcome, Role};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

const fn key(n: u8) -> [u8; 32] {
    [n; 32]
}

fn id(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn linear_group_lifecycle_with_other_event_bridge_and_duplicate_replay() {
    let mut layer = Membership::new();
    let g = id(1);
    assert!(!layer.has_group(g));

    let create = CausalEvent {
        id: g,
        after: Vec::new(),
        role: Role::Auth {
            author: key(1),
            authorization_actor: None,
            group: None,
            action: GroupAction::Create {
                initial_members: vec![(
                    GroupMember::Individual(AuthId::Key(key(1))),
                    Access::manage(),
                )],
            },
        },
    };
    assert_eq!(
        layer.receive(create.clone()).unwrap(),
        vec![(g, Outcome::Applied)]
    );
    assert_eq!(
        layer.receive(create).unwrap(),
        vec![(g, Outcome::Duplicate)]
    );
    assert!(layer.has_group(g));
    assert!(layer.is_effective(&g));

    let note = CausalEvent {
        id: id(2),
        after: vec![g],
        role: Role::Other,
    };
    assert_eq!(
        layer.receive(note).unwrap(),
        vec![(id(2), Outcome::Applied)]
    );

    let add_bob = CausalEvent {
        id: id(3),
        after: vec![id(2)],
        role: Role::Auth {
            author: key(1),
            authorization_actor: None,
            group: Some(g),
            action: GroupAction::Add {
                member: GroupMember::Individual(AuthId::Key(key(2))),
                access: Access::read(),
            },
        },
    };
    assert_eq!(
        layer.receive(add_bob).unwrap(),
        vec![(id(3), Outcome::Applied)]
    );
    assert_eq!(layer.dependencies(&id(3)), Some([g].as_slice()));
    assert!(layer.is_effective(&id(3)));

    let promote_bob = CausalEvent {
        id: id(4),
        after: vec![id(3)],
        role: Role::Auth {
            author: key(1),
            authorization_actor: None,
            group: Some(g),
            action: GroupAction::Promote {
                member: GroupMember::Individual(AuthId::Key(key(2))),
                access: Access::write(),
            },
        },
    };
    assert_eq!(
        layer.receive(promote_bob).unwrap(),
        vec![(id(4), Outcome::Applied)]
    );

    let demote_bob = CausalEvent {
        id: id(5),
        after: vec![id(4)],
        role: Role::Auth {
            author: key(1),
            authorization_actor: None,
            group: Some(g),
            action: GroupAction::Demote {
                member: GroupMember::Individual(AuthId::Key(key(2))),
                access: Access::pull(),
            },
        },
    };
    assert_eq!(
        layer.receive(demote_bob).unwrap(),
        vec![(id(5), Outcome::Applied)]
    );

    let remove_bob = CausalEvent {
        id: id(6),
        after: vec![id(5)],
        role: Role::Auth {
            author: key(1),
            authorization_actor: None,
            group: Some(g),
            action: GroupAction::Remove {
                member: GroupMember::Individual(AuthId::Key(key(2))),
            },
        },
    };
    assert_eq!(
        layer.receive(remove_bob).unwrap(),
        vec![(id(6), Outcome::Applied)]
    );
    assert!(layer.is_effective(&id(6)));

    let members = layer.members(g);
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].0, AuthId::Key(key(1)));
}
