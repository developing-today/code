//! Contract tests for `id_hw_shell::thin_profile` single-room MCU client
//! state machine and postcard-v1 wire codec (`S3.16`, `#27689`, `#28004`, `#10929`).

use id_hw_shell::thin_profile::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_PRESENCE_ITEMS, ThinClient,
    ThinError, ThinFrame, ThinMessage, ThinQos, ThinSyncState, decode_thin_frame,
    encode_thin_frame,
};

fn make_frame(
    sender: [u8; 32],
    sequence: u64,
    qos: ThinQos,
    sync_state: ThinSyncState,
    message: ThinMessage,
) -> ThinFrame {
    ThinFrame {
        sender,
        recipient: None,
        stream_id: 1,
        sequence,
        timestamp_ms: 1_700_000_000_000 + sequence,
        qos,
        sync_state,
        message,
    }
}

#[test]
fn unsubscribed_client_rejects_confirm_unsubscribe_and_inbound_frames() -> Result<(), ThinError> {
    let mut client = ThinClient::new();
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);
    assert!(client.presence().is_empty());
    assert_eq!(client.resume_token(), None);

    assert_eq!(
        client.build_confirm_act([1; 32], "confirm", "yes", 1_000),
        Err(ThinError::NotSubscribed)
    );
    assert_eq!(
        client.unsubscribe([1; 32], "lobby", 1_001),
        Err(ThinError::WrongRoom)
    );

    let head_bytes = encode_thin_frame(&make_frame(
        [2; 32],
        1,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 1,
            head_seq: 1,
            sync_state: ThinSyncState::Live as u8,
        },
    ))?;
    assert_eq!(
        client.apply_frame(&head_bytes),
        Err(ThinError::NotSubscribed)
    );
    Ok(())
}

#[test]
fn subscribe_snapshot_confirm_and_unsubscribe_reset_state_cleanly() -> Result<(), ThinError> {
    let mut client = ThinClient::new();
    let sub_bytes = client.subscribe([0x11; 32], "room-a", 10_000)?;
    assert!(sub_bytes.len() <= THIN_MAX_FRAME_BYTES);
    assert_eq!(client.subscribed_room(), Some("room-a"));
    assert_eq!(
        client.subscribe([0x11; 32], "room-b", 10_001),
        Err(ThinError::AlreadySubscribed)
    );
    assert_eq!(
        client.unsubscribe([0x11; 32], "room-b", 10_002),
        Err(ThinError::WrongRoom)
    );

    let snap_bytes = encode_thin_frame(&make_frame(
        [0x22; 32],
        1,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::SnapshotJoin {
            room_id: "room-a".to_owned(),
            epoch: 4,
            head_seq: 25,
            presence: vec!["ada".to_owned(), "grace".to_owned()],
            resume_token: vec![0xCA, 0xFE],
        },
    ))?;
    let applied = client.apply_frame(&snap_bytes)?;
    assert_eq!(applied.message.room_id(), "room-a");
    assert_eq!(client.epoch(), 4);
    assert_eq!(client.head_seq(), 25);
    assert_eq!(client.presence().len(), 2);
    assert_eq!(client.resume_token(), Some(&[0xCA, 0xFE][..]));

    let (corr_1, confirm_1) = client.build_confirm_act([0x11; 32], "gate", "open", 10_010)?;
    let (corr_2, confirm_2) = client.build_confirm_act([0x11; 32], "gate", "close", 10_020)?;
    assert!(corr_2 > corr_1);
    assert_eq!(
        decode_thin_frame(&confirm_1)?.message,
        ThinMessage::ConfirmAct {
            room_id: "room-a".to_owned(),
            correlation_seq: corr_1,
            form_id: "gate".to_owned(),
            action_id: "open".to_owned(),
        }
    );
    assert!(confirm_2.len() <= THIN_MAX_FRAME_BYTES);

    let unsub_bytes = client.unsubscribe([0x11; 32], "room-a", 10_030)?;
    assert!(unsub_bytes.len() <= THIN_MAX_FRAME_BYTES);
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);
    assert!(client.presence().is_empty());
    assert_eq!(client.resume_token(), None);
    Ok(())
}

#[test]
fn presence_delta_enforces_capacity_idempotent_rejoin_and_atomic_rollback() -> Result<(), ThinError>
{
    let mut client = ThinClient::new();
    let _sub = client.subscribe([1; 32], "cap-room", 1_000)?;

    let full_members: Vec<String> = (0_usize..THIN_MAX_PRESENCE_ITEMS)
        .map(|idx| format!("m{idx:02}"))
        .collect();
    let snap = encode_thin_frame(&make_frame(
        [2; 32],
        1,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::SnapshotJoin {
            room_id: "cap-room".to_owned(),
            epoch: 1,
            head_seq: 10,
            presence: full_members,
            resume_token: vec![1, 2, 3],
        },
    ))?;
    let _applied = client.apply_frame(&snap)?;
    assert_eq!(client.presence().len(), THIN_MAX_PRESENCE_ITEMS);

    // Re-joining an already present member at capacity must succeed.
    let idempotent = encode_thin_frame(&make_frame(
        [2; 32],
        2,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::PresenceDelta {
            room_id: "cap-room".to_owned(),
            epoch: 1,
            seq: 11,
            joined: vec!["m00".to_owned()],
            left: Vec::new(),
            sync_state: ThinSyncState::Live as u8,
        },
    ))?;
    let _applied = client.apply_frame(&idempotent)?;
    assert_eq!(client.head_seq(), 11);
    assert_eq!(client.presence().len(), THIN_MAX_PRESENCE_ITEMS);

    // Leaving one member frees a slot for one new member in the same delta.
    let swap = encode_thin_frame(&make_frame(
        [2; 32],
        3,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::PresenceDelta {
            room_id: "cap-room".to_owned(),
            epoch: 1,
            seq: 12,
            joined: vec!["new-a".to_owned()],
            left: vec!["m01".to_owned()],
            sync_state: ThinSyncState::Live as u8,
        },
    ))?;
    let _applied = client.apply_frame(&swap)?;
    assert!(!client.presence().contains("m01"));
    assert!(client.presence().contains("new-a"));
    assert_eq!(client.head_seq(), 12);

    // Adding a brand-new member with no departure overflows and leaves state unchanged.
    let overflow = encode_thin_frame(&make_frame(
        [2; 32],
        4,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::PresenceDelta {
            room_id: "cap-room".to_owned(),
            epoch: 1,
            seq: 13,
            joined: vec!["overflow-user".to_owned()],
            left: Vec::new(),
            sync_state: ThinSyncState::Live as u8,
        },
    ))?;
    assert_eq!(client.apply_frame(&overflow), Err(ThinError::PresenceFull));
    assert!(!client.presence().contains("overflow-user"));
    assert_eq!(client.head_seq(), 12);
    Ok(())
}

#[test]
fn display_strip_budget_resets_across_frame_ids_and_snapshots() -> Result<(), ThinError> {
    let mut client = ThinClient::new();
    let _sub = client.subscribe([1; 32], "disp", 1_000)?;

    // 12 strips * 768 bytes = 9,216 bytes <= 9,600 bytes (ESP32_MAX_FRAME_RAM_STRIP_BYTES).
    assert_eq!(ESP32_MAX_FRAME_RAM_STRIP_BYTES, 9_600);
    for idx in 0_u16..12_u16 {
        let strip = encode_thin_frame(&make_frame(
            [2; 32],
            u64::from(idx) + 1,
            ThinQos::PresenceBestEffort,
            ThinSyncState::Live,
            ThinMessage::DisplayStrip {
                room_id: "disp".to_owned(),
                frame_id: 1,
                strip_index: idx,
                strip_count: 12,
                y_offset: idx,
                width: 384,
                height: 1,
                rgb565_bytes: vec![0x55; 768],
            },
        ))?;
        let _applied = client.apply_frame(&strip)?;
    }

    // 13th strip on the same frame_id exceeds 9,600 bytes.
    let overflow = encode_thin_frame(&make_frame(
        [2; 32],
        20,
        ThinQos::PresenceBestEffort,
        ThinSyncState::Live,
        ThinMessage::DisplayStrip {
            room_id: "disp".to_owned(),
            frame_id: 1,
            strip_index: 12,
            strip_count: 13,
            y_offset: 12,
            width: 384,
            height: 1,
            rgb565_bytes: vec![0x66; 768],
        },
    ))?;
    assert_eq!(
        client.apply_frame(&overflow),
        Err(ThinError::DisplayBudgetExceeded)
    );

    // Switching to frame_id 2 resets the strip RAM accumulator cleanly.
    let next_frame_strip = encode_thin_frame(&make_frame(
        [2; 32],
        21,
        ThinQos::PresenceBestEffort,
        ThinSyncState::Live,
        ThinMessage::DisplayStrip {
            room_id: "disp".to_owned(),
            frame_id: 2,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 384,
            height: 1,
            rgb565_bytes: vec![0x77; 768],
        },
    ))?;
    let _applied = client.apply_frame(&next_frame_strip)?;

    // Oversized raw frame buffer rejected before decode allocation.
    let oversized = vec![0_u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );
    Ok(())
}

#[test]
fn epoch_regression_is_rejected_while_epoch_bump_allows_head_reset() -> Result<(), ThinError> {
    let mut client = ThinClient::new();
    let _sub = client.subscribe([1; 32], "mono", 1_000)?;

    let init = encode_thin_frame(&make_frame(
        [2; 32],
        1,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "mono".to_owned(),
            epoch: 3,
            head_seq: 50,
            sync_state: ThinSyncState::Live as u8,
        },
    ))?;
    let _applied = client.apply_frame(&init)?;
    assert_eq!((client.epoch(), client.head_seq()), (3, 50));

    // Lower epoch rejected even with higher head_seq.
    let old_epoch = encode_thin_frame(&make_frame(
        [2; 32],
        2,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "mono".to_owned(),
            epoch: 2,
            head_seq: 99,
            sync_state: ThinSyncState::Live as u8,
        },
    ))?;
    assert_eq!(
        client.apply_frame(&old_epoch),
        Err(ThinError::SequenceRegression)
    );

    // Higher epoch resets head_seq cleanly.
    let new_epoch = encode_thin_frame(&make_frame(
        [2; 32],
        3,
        ThinQos::StateReliable,
        ThinSyncState::Stale,
        ThinMessage::JournalHead {
            room_id: "mono".to_owned(),
            epoch: 4,
            head_seq: 0,
            sync_state: ThinSyncState::Stale as u8,
        },
    ))?;
    let _applied = client.apply_frame(&new_epoch)?;
    assert_eq!((client.epoch(), client.head_seq()), (4, 0));

    // Verify ThinError implements Display cleanly.
    let rendered = format!("{}", ThinError::SequenceRegression);
    assert!(!rendered.is_empty());
    Ok(())
}
