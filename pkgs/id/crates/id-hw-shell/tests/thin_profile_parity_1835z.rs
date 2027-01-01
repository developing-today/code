//! Contract & parity tests for `id-hw-shell` `WireProfile::Thin` codec bounds
//! and single-room `ThinClient` state machine (Refs #10929, #27689, #28004).

use id_hw_shell::thin_profile::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES,
    THIN_MAX_PRESENCE_ITEMS, ThinClient, ThinError, ThinFrame, ThinMessage, ThinQos, ThinSyncState,
    decode_thin_frame, encode_thin_frame,
};

fn snapshot_join_frame(
    room_id: &str,
    epoch: u64,
    head_seq: u64,
    presence: &[&str],
    resume_token: &[u8],
) -> ThinFrame {
    ThinFrame {
        sender: [0x11; 32],
        recipient: None,
        stream_id: 1,
        sequence: head_seq,
        timestamp_ms: 10_000 + head_seq,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::SnapshotJoin {
            room_id: room_id.to_owned(),
            epoch,
            head_seq,
            presence: presence.iter().map(|s| (*s).to_owned()).collect(),
            resume_token: resume_token.to_vec(),
        },
    }
}

fn journal_head_frame(
    room_id: &str,
    epoch: u64,
    head_seq: u64,
    sync_state: ThinSyncState,
    msg_sync_byte: u8,
) -> ThinFrame {
    ThinFrame {
        sender: [0x22; 32],
        recipient: None,
        stream_id: 1,
        sequence: head_seq,
        timestamp_ms: 20_000 + head_seq,
        qos: ThinQos::StateReliable,
        sync_state,
        message: ThinMessage::JournalHead {
            room_id: room_id.to_owned(),
            epoch,
            head_seq,
            sync_state: msg_sync_byte,
        },
    }
}

#[test]
fn thin_profile_constants_and_decode_bounds_are_enforced() -> Result<(), String> {
    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);
    assert_eq!(THIN_MAX_DISPLAY_STRIP_BYTES, 768);
    assert!(ESP32_MAX_FRAME_RAM_STRIP_BYTES >= THIN_MAX_DISPLAY_STRIP_BYTES);
    assert!(THIN_MAX_PRESENCE_ITEMS > 0);

    // Oversized buffer rejected before parsing.
    let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );

    // Empty / truncated buffer rejected.
    assert_eq!(decode_thin_frame(&[]), Err(ThinError::Truncated));

    // Trailing bytes after a valid encoded frame rejected.
    let valid_bytes = encode_thin_frame(&snapshot_join_frame(
        "bridge",
        1,
        5,
        &["ada"],
        &[0xAA, 0xBB],
    ))
    .map_err(|e| format!("encode_thin_frame failed: {e}"))?;
    let mut with_trailing = valid_bytes.clone();
    with_trailing.push(0x00);
    assert_eq!(
        decode_thin_frame(&with_trailing),
        Err(ThinError::Trailing(1))
    );

    let decoded =
        decode_thin_frame(&valid_bytes).map_err(|e| format!("decode_thin_frame failed: {e}"))?;
    assert_eq!(decoded.message.room_id(), "bridge");
    Ok(())
}

#[test]
fn thin_client_enforces_single_room_occupancy_and_clean_unsubscribe_reset() -> Result<(), String> {
    let mut client = ThinClient::new();
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);
    assert!(client.presence().is_empty());
    assert_eq!(client.resume_token(), None);

    // Operations requiring an active room fail when unsubscribed.
    assert_eq!(
        client.build_confirm_act([1; 32], "form-1", "ok", 1_000),
        Err(ThinError::NotSubscribed)
    );
    let snap_bytes = encode_thin_frame(&snapshot_join_frame("lobby", 1, 1, &["ada"], &[0x01]))
        .map_err(|e| format!("encode snapshot failed: {e}"))?;
    assert_eq!(
        client.apply_frame(&snap_bytes),
        Err(ThinError::NotSubscribed)
    );

    // Subscribe to first room, then reject second concurrent room.
    let sub_bytes = client
        .subscribe([1; 32], "lobby", 1_001)
        .map_err(|e| format!("subscribe failed: {e}"))?;
    assert!(sub_bytes.len() <= THIN_MAX_FRAME_BYTES);
    assert_eq!(client.subscribed_room(), Some("lobby"));
    assert_eq!(
        client.subscribe([1; 32], "arcade", 1_002),
        Err(ThinError::AlreadySubscribed)
    );

    // Unsubscribing wrong room fails without clearing state.
    assert_eq!(
        client.unsubscribe([1; 32], "arcade", 1_003),
        Err(ThinError::WrongRoom)
    );
    assert_eq!(client.subscribed_room(), Some("lobby"));

    // Apply snapshot, confirm act correlation increments, then unsubscribe resets all state.
    client
        .apply_frame(&snap_bytes)
        .map_err(|e| format!("apply snapshot failed: {e}"))?;
    assert_eq!(client.epoch(), 1);
    assert_eq!(client.head_seq(), 1);
    assert!(client.presence().contains("ada"));
    assert_eq!(client.resume_token(), Some(&[0x01][..]));

    let (corr1, act1) = client
        .build_confirm_act([1; 32], "door", "unlock", 1_004)
        .map_err(|e| format!("build_confirm_act 1 failed: {e}"))?;
    let (corr2, act2) = client
        .build_confirm_act([1; 32], "door", "lock", 1_005)
        .map_err(|e| format!("build_confirm_act 2 failed: {e}"))?;
    assert!(corr2 > corr1);
    assert!(act1.len() <= THIN_MAX_FRAME_BYTES);
    assert!(act2.len() <= THIN_MAX_FRAME_BYTES);

    let unsub_bytes = client
        .unsubscribe([1; 32], "lobby", 1_006)
        .map_err(|e| format!("unsubscribe failed: {e}"))?;
    assert!(unsub_bytes.len() <= THIN_MAX_FRAME_BYTES);
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);
    assert!(client.presence().is_empty());
    assert_eq!(client.resume_token(), None);
    Ok(())
}

#[test]
fn thin_client_enforces_monotonic_epoch_head_and_room_matching() -> Result<(), String> {
    let mut client = ThinClient::new();
    client
        .subscribe([1; 32], "ops", 1_000)
        .map_err(|e| format!("subscribe ops failed: {e}"))?;

    let snap = encode_thin_frame(&snapshot_join_frame(
        "ops",
        3,
        42,
        &["alice", "bob"],
        &[0xCA, 0xFE],
    ))
    .map_err(|e| format!("encode snap failed: {e}"))?;
    client
        .apply_frame(&snap)
        .map_err(|e| format!("apply snap failed: {e}"))?;
    assert_eq!(client.epoch(), 3);
    assert_eq!(client.head_seq(), 42);
    assert_eq!(client.presence().len(), 2);

    // Wrong room rejected.
    let wrong_room = encode_thin_frame(&journal_head_frame(
        "other",
        3,
        43,
        ThinSyncState::Live,
        ThinSyncState::Live as u8,
    ))
    .map_err(|e| format!("encode wrong_room failed: {e}"))?;
    assert_eq!(client.apply_frame(&wrong_room), Err(ThinError::WrongRoom));

    // Regressing head_seq within the same epoch rejected.
    let reg_head = encode_thin_frame(&journal_head_frame(
        "ops",
        3,
        41,
        ThinSyncState::Live,
        ThinSyncState::Live as u8,
    ))
    .map_err(|e| format!("encode reg_head failed: {e}"))?;
    assert_eq!(
        client.apply_frame(&reg_head),
        Err(ThinError::SequenceRegression)
    );

    // Regressing epoch rejected even with higher head_seq.
    let reg_epoch = encode_thin_frame(&journal_head_frame(
        "ops",
        2,
        999,
        ThinSyncState::Live,
        ThinSyncState::Live as u8,
    ))
    .map_err(|e| format!("encode reg_epoch failed: {e}"))?;
    assert_eq!(
        client.apply_frame(&reg_epoch),
        Err(ThinError::SequenceRegression)
    );

    // Epoch bump allows head_seq to reset cleanly.
    let bumped = encode_thin_frame(&journal_head_frame(
        "ops",
        4,
        1,
        ThinSyncState::Live,
        ThinSyncState::Live as u8,
    ))
    .map_err(|e| format!("encode bumped failed: {e}"))?;
    client
        .apply_frame(&bumped)
        .map_err(|e| format!("apply bumped failed: {e}"))?;
    assert_eq!(client.epoch(), 4);
    assert_eq!(client.head_seq(), 1);
    Ok(())
}
