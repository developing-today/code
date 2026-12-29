#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cbor_core::Value;
use id_core::membership::AuthId;
use id_core::membership::body::{BodyError, TAG, VERSION, decode_body, encode_body};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

#[test]
fn duplicate_individual_and_group_members_rejected_on_encode() {
    let dup_ind = GroupAction::Create {
        initial_members: vec![
            (
                GroupMember::Individual(AuthId::Key([1; 32])),
                Access::read(),
            ),
            (
                GroupMember::Individual(AuthId::Key([1; 32])),
                Access::manage(),
            ),
        ],
    };
    let err = encode_body(&dup_ind).unwrap_err();
    assert!(matches!(err, BodyError::Unencodable(_)));
    assert!(err.to_string().contains("duplicate"));

    let g = AuthId::Group(Hash::digest(b"dup-group"));
    let dup_grp = GroupAction::Create {
        initial_members: vec![
            (GroupMember::Group(g), Access::write()),
            (GroupMember::Group(g), Access::write()),
        ],
    };
    let err = encode_body(&dup_grp).unwrap_err();
    assert!(matches!(err, BodyError::Unencodable(_)));
}

#[test]
fn duplicate_members_rejected_on_decode_while_distinct_succeeds() {
    let mut id_bytes = vec![1_u8];
    id_bytes.extend_from_slice(Hash::digest(b"dup-group-wire").as_bytes());
    let pair = |lvl: u64| {
        Value::Array(vec![
            Value::Array(vec![
                Value::Unsigned(1),
                Value::ByteString(id_bytes.clone().into()),
            ]),
            Value::Unsigned(lvl),
        ])
    };
    let wire_dup = Value::Array(vec![
        Value::TextString(TAG.into()),
        Value::Unsigned(VERSION),
        Value::TextString("create".into()),
        Value::Array(vec![pair(0), pair(3)]),
    ])
    .encode();
    let err = decode_body(&wire_dup).unwrap_err();
    assert!(matches!(err, BodyError::Shape(_)));
    assert!(err.to_string().contains("duplicate"));

    let distinct = GroupAction::Create {
        initial_members: vec![
            (
                GroupMember::Individual(AuthId::Key([10; 32])),
                Access::read(),
            ),
            (
                GroupMember::Individual(AuthId::Key([11; 32])),
                Access::read(),
            ),
            (
                GroupMember::Group(AuthId::Group(Hash::digest(b"distinct-g"))),
                Access::read(),
            ),
        ],
    };
    let encoded = encode_body(&distinct).unwrap();
    assert_eq!(decode_body(&encoded).unwrap(), Some(distinct));
}
