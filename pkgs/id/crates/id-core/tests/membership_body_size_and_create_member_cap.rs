#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cbor_core::Value;
use id_core::membership::AuthId;
use id_core::membership::body::{
    BodyError, CLAIM, MAX_BODY_BYTES, MAX_CREATE_MEMBERS, TAG, VERSION, decode_body, encode_body,
};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};

fn distinct_member(idx: usize) -> GroupMember<AuthId> {
    let mut key = [0_u8; 32];
    let bytes = (idx as u64).to_be_bytes();
    key[..8].copy_from_slice(&bytes);
    GroupMember::Individual(AuthId::Key(key))
}

#[test]
fn create_at_exact_member_cap_round_trips_and_cap_plus_one_rejects() {
    let at_cap: Vec<(GroupMember<AuthId>, Access<()>)> = (0..MAX_CREATE_MEMBERS)
        .map(|i| (distinct_member(i), Access::read()))
        .collect();
    let action_ok = GroupAction::Create {
        initial_members: at_cap,
    };
    let encoded = encode_body(&action_ok).unwrap();
    assert!(encoded.len() <= MAX_BODY_BYTES);
    assert_eq!(decode_body(&encoded).unwrap(), Some(action_ok));

    let over_cap: Vec<(GroupMember<AuthId>, Access<()>)> = (0..=MAX_CREATE_MEMBERS)
        .map(|i| (distinct_member(i), Access::read()))
        .collect();
    let action_err = GroupAction::Create {
        initial_members: over_cap,
    };
    assert!(matches!(
        encode_body(&action_err),
        Err(BodyError::Unencodable(_))
    ));

    let raw_pairs: Vec<Value<'static>> = (0..=MAX_CREATE_MEMBERS)
        .map(|i| {
            let mut id = vec![0_u8];
            let mut key = [0_u8; 32];
            key[..8].copy_from_slice(&(i as u64).to_be_bytes());
            id.extend_from_slice(&key);
            Value::Array(vec![
                Value::Array(vec![Value::Unsigned(0), Value::ByteString(id.into())]),
                Value::Unsigned(1),
            ])
        })
        .collect();
    let raw_over = Value::Array(vec![
        Value::TextString(TAG.into()),
        Value::Unsigned(VERSION),
        Value::TextString("create".into()),
        Value::Array(raw_pairs),
    ])
    .encode();
    assert!(matches!(decode_body(&raw_over), Err(BodyError::Shape(_))));
}

#[test]
fn body_exceeding_max_body_bytes_returns_oversized() {
    let mut oversized = CLAIM.to_vec();
    oversized.resize(MAX_BODY_BYTES + 1, 0);
    assert_eq!(
        decode_body(&oversized),
        Err(BodyError::Oversized(MAX_BODY_BYTES + 1))
    );
}
