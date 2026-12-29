#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::AuthId;
use id_core::membership::body::{CLAIM, decode_body, encode_body};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

const fn ind(byte: u8) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key([byte; 32]))
}

fn grp(seed: &[u8]) -> GroupMember<AuthId> {
    GroupMember::Group(AuthId::Group(Hash::digest(seed)))
}

#[test]
fn all_group_actions_and_access_levels_round_trip_canonically() {
    let actions = vec![
        GroupAction::Create {
            initial_members: Vec::new(),
        },
        GroupAction::Create {
            initial_members: vec![
                (ind(1), Access::pull()),
                (ind(2), Access::read()),
                (ind(3), Access::write()),
                (ind(4), Access::manage()),
                (grp(b"nested-group-a"), Access::read()),
            ],
        },
        GroupAction::Add {
            member: ind(5),
            access: Access::pull(),
        },
        GroupAction::Add {
            member: grp(b"nested-group-b"),
            access: Access::write(),
        },
        GroupAction::Remove { member: ind(6) },
        GroupAction::Remove {
            member: grp(b"nested-group-c"),
        },
        GroupAction::Promote {
            member: ind(7),
            access: Access::manage(),
        },
        GroupAction::Demote {
            member: ind(8),
            access: Access::read(),
        },
    ];

    for action in actions {
        let encoded = encode_body(&action).unwrap();
        assert!(encoded.starts_with(CLAIM));
        let decoded = decode_body(&encoded).unwrap().unwrap();
        assert_eq!(decoded, action);
        assert_eq!(encode_body(&decoded).unwrap(), encoded);
    }
}
