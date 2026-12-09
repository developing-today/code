#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::groups::event::{
    EventBody, MAX_AFTER, MAX_CREATE_MEMBERS, MAX_EVENT_BYTES, TAG, VERSION, decode, encode,
};
use id_events::groups::{Body, Create, Event, Policy, Role, Template};
use p2panda_core::Hash;

#[test]
fn group_event_constants_match_v2_wire_contract() {
    assert_eq!(TAG, "group.event");
    assert_eq!(VERSION, 2);
    assert_eq!(MAX_EVENT_BYTES, 1024 * 1024);
    assert_eq!(MAX_AFTER, 256);
    assert_eq!(MAX_CREATE_MEMBERS, 256);
}

#[test]
fn encode_and_decode_roundtrip_create_event() {
    let author = [0x11u8; 32];
    let event = Event {
        id: Hash::new(b"create-event-1"),
        author,
        after: Vec::new(),
        group: None,
        at: Some(1_700_000_000),
        body: Body::Create(Create {
            template: Template::Team,
            policy: Policy::default(),
            members: vec![(author, Role::Admin)],
            admins_on_create: true,
        }),
    };

    let bytes = encode(&event).unwrap();
    let decoded = decode(&bytes).unwrap();
    assert_eq!(decoded.id, event.id);
    assert_eq!(decoded.author, author);
    assert_eq!(decoded.at, Some(1_700_000_000));
    assert!(matches!(decoded.body, EventBody::Group(_)));
}

#[test]
fn decode_rejects_empty_and_corrupt_payloads() {
    assert!(decode(&[]).is_err());
    assert!(decode(b"not-valid-cbor-or-json").is_err());
}
