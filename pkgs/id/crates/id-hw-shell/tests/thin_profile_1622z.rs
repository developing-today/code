//! Integration tests for [`ThinClient`] single-room occupancy and
//! canonical postcard-v1 thin wire bounds (`S3.16`, `#27689`).

use id_hw_shell::thin_profile::{
    THIN_MAX_FRAME_BYTES, ThinClient, ThinError, ThinMessage, ThinQos, ThinSyncState,
    decode_thin_frame, encode_thin_frame,
};

#[test]
fn thin_client_enforces_single_room_occupancy_and_clean_unsubscribe() -> Result<(), String> {
    let sender = [0x42u8; 32];
    let mut client = ThinClient::new();
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);
    assert!(client.presence().is_empty());
    assert_eq!(client.resume_token(), None);

    // Subscribe to the first room and verify the emitted frame round-trips.
    let sub_bytes = client
        .subscribe(sender, "room/lobby", 1_000)
        .map_err(|err| err.to_string())?;
    assert!(sub_bytes.len() <= THIN_MAX_FRAME_BYTES);
    assert_eq!(client.subscribed_room(), Some("room/lobby"));

    let decoded = decode_thin_frame(&sub_bytes).map_err(|err| err.to_string())?;
    assert_eq!(decoded.sender, sender);
    assert_eq!(decoded.qos, ThinQos::ControlCritical);
    assert_eq!(decoded.sync_state, ThinSyncState::Live);
    assert_eq!(
        decoded.message,
        ThinMessage::SubscribeRoom {
            room_id: "room/lobby".to_owned(),
            resume_token: None,
        }
    );

    // Subscribing to a second room while occupied fails with AlreadySubscribed.
    assert_eq!(
        client.subscribe(sender, "room/other", 1_010),
        Err(ThinError::AlreadySubscribed)
    );
    assert_eq!(client.subscribed_room(), Some("room/lobby"));

    // Unsubscribing a different room fails with WrongRoom.
    assert_eq!(
        client.unsubscribe(sender, "room/other", 1_020),
        Err(ThinError::WrongRoom)
    );

    // Unsubscribing the active room emits UnsubscribeRoom and resets state.
    let unsub_bytes = client
        .unsubscribe(sender, "room/lobby", 1_030)
        .map_err(|err| err.to_string())?;
    assert_eq!(client.subscribed_room(), None);
    let unsub_frame = decode_thin_frame(&unsub_bytes).map_err(|err| err.to_string())?;
    assert_eq!(
        unsub_frame.message,
        ThinMessage::UnsubscribeRoom {
            room_id: "room/lobby".to_owned(),
        }
    );

    // Re-subscribing after clean unsubscribe succeeds.
    let resub_bytes = client
        .subscribe(sender, "room/next", 1_040)
        .map_err(|err| err.to_string())?;
    let reencoded =
        encode_thin_frame(&decode_thin_frame(&resub_bytes).map_err(|err| err.to_string())?)
            .map_err(|err| err.to_string())?;
    assert_eq!(resub_bytes, reencoded);
    assert_eq!(client.subscribed_room(), Some("room/next"));
    Ok(())
}

#[test]
fn decode_thin_frame_rejects_oversized_truncated_and_trailing_inputs() -> Result<(), String> {
    let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );

    assert_eq!(decode_thin_frame(&[]), Err(ThinError::Truncated));

    let mut client = ThinClient::new();
    let mut valid_with_trailing = client
        .subscribe([0x11u8; 32], "room/check", 2_000)
        .map_err(|err| err.to_string())?;
    valid_with_trailing.push(0xff);
    assert_eq!(
        decode_thin_frame(&valid_with_trailing),
        Err(ThinError::Trailing(1))
    );
    Ok(())
}
