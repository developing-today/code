#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived table tests for `id_core::membership::body`.

use id_core::membership::AuthId;
use id_core::membership::body::{
    BodyError, CLAIM, MAX_BODY_BYTES, MAX_CREATE_MEMBERS, TAG, VERSION, decode_body, encode_body,
};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

fn key_id(seed: u8) -> AuthId {
    AuthId::Key([seed; 32])
}

fn group_id(label: &[u8]) -> AuthId {
    AuthId::Group(Hash::digest(label))
}

fn individual(seed: u8) -> GroupMember<AuthId> {
    GroupMember::Individual(key_id(seed))
}

#[test]
fn spec_table_membership_body_constants_and_round_trip() {
    assert_eq!(TAG, "group.op");
    assert_eq!(VERSION, 1);
    assert_eq!(MAX_BODY_BYTES, 16 * 1024);
    assert_eq!(MAX_CREATE_MEMBERS, 256);
    assert_eq!(CLAIM, b"\x84\x68group.op");

    let sub_group = GroupMember::Group(group_id(b"sub-group-1"));
    let actions = vec![
        GroupAction::Create {
            initial_members: vec![
                (individual(1), Access::manage()),
                (individual(2), Access::write()),
                (individual(3), Access::read()),
                (individual(4), Access::pull()),
                (sub_group, Access::read()),
            ],
        },
        GroupAction::Create {
            initial_members: Vec::new(),
        },
        GroupAction::Add {
            member: individual(10),
            access: Access::write(),
        },
        GroupAction::Add {
            member: sub_group,
            access: Access::pull(),
        },
        GroupAction::Remove {
            member: individual(11),
        },
        GroupAction::Remove { member: sub_group },
        GroupAction::Promote {
            member: individual(12),
            access: Access::manage(),
        },
        GroupAction::Demote {
            member: individual(13),
            access: Access::read(),
        },
    ];

    for action in actions {
        let encoded = encode_body(&action).unwrap();
        assert!(encoded.starts_with(CLAIM));
        assert!(encoded.len() <= MAX_BODY_BYTES);
        let decoded = decode_body(&encoded).unwrap().unwrap();
        assert_eq!(decoded, action);
        assert_eq!(encode_body(&decoded).unwrap(), encoded);
    }
}

#[test]
fn spec_table_membership_body_non_claim_is_content() {
    let content_cases: [&[u8]; 4] = [
        b"",
        b"plain content payload",
        b"\x83\x68group.op",
        b"\x84\x67group.o",
    ];
    for payload in content_cases {
        assert_eq!(decode_body(payload), Ok(None));
    }
}

#[test]
fn spec_table_membership_body_encode_rejection_matrix() {
    let mut conditional_access = Access::read();
    conditional_access.conditions = Some(());
    let cond_action = GroupAction::Add {
        member: individual(20),
        access: conditional_access,
    };
    assert!(matches!(
        encode_body(&cond_action),
        Err(BodyError::Unencodable(_))
    ));

    let too_many: Vec<(GroupMember<AuthId>, Access<()>)> = (0..=MAX_CREATE_MEMBERS)
        .map(|idx| {
            let mut key = [0u8; 32];
            key[..8].copy_from_slice(&(idx as u64).to_be_bytes());
            (GroupMember::Individual(AuthId::Key(key)), Access::read())
        })
        .collect();
    assert!(matches!(
        encode_body(&GroupAction::Create {
            initial_members: too_many,
        }),
        Err(BodyError::Unencodable(_))
    ));

    let dup_action = GroupAction::Create {
        initial_members: vec![
            (individual(30), Access::read()),
            (individual(30), Access::write()),
        ],
    };
    assert!(matches!(
        encode_body(&dup_action),
        Err(BodyError::Unencodable(_))
    ));
}

#[test]
fn spec_table_membership_body_decode_rejection_matrix() {
    let mut oversized = CLAIM.to_vec();
    oversized.resize(MAX_BODY_BYTES + 1, 0x00);
    assert_eq!(
        decode_body(&oversized),
        Err(BodyError::Oversized(MAX_BODY_BYTES + 1))
    );

    let truncated = CLAIM.to_vec();
    assert!(matches!(decode_body(&truncated), Err(BodyError::Cbor(_))));

    // Canonical CBOR: ["group.op", 2, "remove", []]
    let bad_version = b"\x84\x68group.op\x02\x66remove\x80";
    assert_eq!(decode_body(bad_version), Err(BodyError::Version(2)));

    // Canonical CBOR: ["group.op", 1, "bogus", []]
    let bad_kind = b"\x84\x68group.op\x01\x65bogus\x80";
    assert_eq!(
        decode_body(bad_kind),
        Err(BodyError::Kind("bogus".to_owned()))
    );

    // Canonical CBOR: ["group.op", 1, "remove", []] (missing member argument)
    let bad_shape = b"\x84\x68group.op\x01\x66remove\x80";
    assert!(matches!(decode_body(bad_shape), Err(BodyError::Shape(_))));
}
