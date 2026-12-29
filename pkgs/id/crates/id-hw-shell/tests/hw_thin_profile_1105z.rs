//! Integration tests for `id_hw_shell::thin_profile` (`S3.16`).
//!
//! Verifies initial `ThinClient` state, single-room subscribe/unsubscribe
//! frame round-trips, and guard errors (`AlreadySubscribed`, `WrongRoom`,
//! invalid room IDs).

use id_hw_shell::thin_profile::{
    ThinClient, ThinError, ThinMessage, ThinQos, ThinSyncState, decode_thin_frame,
    encode_thin_frame,
};

#[test]
fn thin_client_initial_state_is_empty() {
    let client = ThinClient::new();
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);
    assert!(client.presence().is_empty());
    assert_eq!(client.resume_token(), None);
}

#[test]
fn thin_client_subscribe_and_unsubscribe_round_trip() -> Result<(), ThinError> {
    let mut client = ThinClient::new();
    let sender = [0x2Au8; 32];

    let sub_bytes = client.subscribe(sender, "room-alpha", 1_700_000_000_000)?;
    assert_eq!(client.subscribed_room(), Some("room-alpha"));

    let sub_frame = decode_thin_frame(&sub_bytes)?;
    assert_eq!(sub_frame.sender, sender);
    assert_eq!(sub_frame.recipient, None);
    assert_eq!(sub_frame.stream_id, 1);
    assert_eq!(sub_frame.sequence, 1);
    assert_eq!(sub_frame.timestamp_ms, 1_700_000_000_000);
    assert_eq!(sub_frame.qos, ThinQos::ControlCritical);
    assert_eq!(sub_frame.sync_state, ThinSyncState::Live);
    assert_eq!(
        sub_frame.message,
        ThinMessage::SubscribeRoom {
            room_id: String::from("room-alpha"),
            resume_token: None,
        }
    );

    let reencoded = encode_thin_frame(&sub_frame)?;
    assert_eq!(reencoded, sub_bytes);

    let unsub_bytes = client.unsubscribe(sender, "room-alpha", 1_700_000_001_000)?;
    assert_eq!(client.subscribed_room(), None);

    let unsub_frame = decode_thin_frame(&unsub_bytes)?;
    assert_eq!(unsub_frame.sequence, 2);
    assert_eq!(
        unsub_frame.message,
        ThinMessage::UnsubscribeRoom {
            room_id: String::from("room-alpha"),
        }
    );
    Ok(())
}

#[test]
fn thin_client_enforces_single_room_and_room_match_guards() -> Result<(), ThinError> {
    let mut client = ThinClient::new();
    let sender = [0x11u8; 32];

    assert_eq!(
        client.unsubscribe(sender, "room-alpha", 100),
        Err(ThinError::WrongRoom)
    );
    assert!(client.subscribe(sender, "", 100).is_err());

    let _sub = client.subscribe(sender, "room-alpha", 200)?;
    assert_eq!(
        client.subscribe(sender, "room-beta", 300),
        Err(ThinError::AlreadySubscribed)
    );
    assert_eq!(
        client.unsubscribe(sender, "room-beta", 400),
        Err(ThinError::WrongRoom)
    );
    assert_eq!(client.subscribed_room(), Some("room-alpha"));
    Ok(())
}
