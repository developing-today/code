#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cbor_core::Value;
use id_core::membership::AuthId;
use id_core::membership::body::{BodyError, CLAIM, TAG, VERSION, decode_body, encode_body};
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_auth::{Access, AccessLevel};

#[test]
fn access_with_conditions_is_unencodable() {
    let action = GroupAction::Promote {
        member: GroupMember::Individual(AuthId::Key([3; 32])),
        access: Access {
            conditions: Some(()),
            level: AccessLevel::Manage,
        },
    };
    assert!(matches!(
        encode_body(&action),
        Err(BodyError::Unencodable(_))
    ));
}

#[test]
fn invalid_access_levels_and_wrong_arg_arity_return_shape_error() {
    let mut id = vec![0_u8];
    id.extend_from_slice(&[9_u8; 32]);
    let member = Value::Array(vec![Value::Unsigned(0), Value::ByteString(id.into())]);

    for bad_level in [4_u64, 99] {
        let body = Value::Array(vec![
            Value::TextString(TAG.into()),
            Value::Unsigned(VERSION),
            Value::TextString("join".into()),
            Value::Array(vec![member.clone(), Value::Unsigned(bad_level)]),
        ])
        .encode();
        assert!(matches!(decode_body(&body), Err(BodyError::Shape(_))));
    }

    for kind in ["join", "promote", "demote"] {
        let too_short = Value::Array(vec![
            Value::TextString(TAG.into()),
            Value::Unsigned(VERSION),
            Value::TextString(kind.into()),
            Value::Array(vec![member.clone()]),
        ])
        .encode();
        assert!(matches!(decode_body(&too_short), Err(BodyError::Shape(_))));
    }

    let remove_extra = Value::Array(vec![
        Value::TextString(TAG.into()),
        Value::Unsigned(VERSION),
        Value::TextString("remove".into()),
        Value::Array(vec![member, Value::Unsigned(1)]),
    ])
    .encode();
    assert!(matches!(
        decode_body(&remove_extra),
        Err(BodyError::Shape(_))
    ));
}

#[test]
fn non_canonical_encoding_and_truncated_bodies_are_refused() {
    let valid = encode_body(&GroupAction::Remove {
        member: GroupMember::Individual(AuthId::Key([5; 32])),
    })
    .unwrap();

    // Non-minimal unsigned integer encoding for VERSION=1 (0x18 0x01 instead of 0x01).
    let mut non_canonical = valid[..CLAIM.len()].to_vec();
    non_canonical.extend_from_slice(&[0x18, 0x01]);
    non_canonical.extend_from_slice(&valid[CLAIM.len() + 1..]);
    assert!(decode_body(&non_canonical).is_err());

    for cut in CLAIM.len()..valid.len() {
        assert!(matches!(
            decode_body(&valid[..cut]),
            Err(BodyError::Cbor(_))
        ));
    }
}
