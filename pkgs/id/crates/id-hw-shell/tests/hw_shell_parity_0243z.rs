//! Cross-platform `WireProfile::Thin` state-machine parity tests for
//! `id-hw-shell` (Refs #10929, #27689, #28004).
//!
//! Covers single-room occupancy, monotonic epoch/head_seq transitions,
//! atomic `PresenceFull` rollback, RGB565 multi-strip RAM budget accounting
//! across frame-id switches, and correlated `ConfirmAct` sequencing.

use id_hw_shell::thin_profile::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_PRESENCE_ITEMS, ThinClient,
    ThinError, ThinFrame, ThinMessage, ThinQos, ThinSyncState, decode_thin_frame,
    encode_thin_frame,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn sample_sender(byte: u8) -> [u8; 32] {
    [byte; 32]
}

#[test]
fn thin_client_enforces_single_room_occupancy_and_unsubscribe_reset() -> TestResult {
    let mut client = ThinClient::new();
    let dev = sample_sender(0x11);
    let host = sample_sender(0x22);

    assert_eq!(
        client.build_confirm_act(dev, "confirm-1", "accept", 1_000),
        Err(ThinError::NotSubscribed)
    );

    let sub_bytes = client.subscribe(dev, "room-alpha", 1_001)?;
    assert!(sub_bytes.len() <= THIN_MAX_FRAME_BYTES);
    assert_eq!(client.subscribed_room(), Some("room-alpha"));

    assert_eq!(
        client.subscribe(dev, "room-beta", 1_002),
        Err(ThinError::AlreadySubscribed)
    );

    let snap = encode_thin_frame(&ThinFrame {
        sender: host,
        recipient: None,
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 1_003,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::SnapshotJoin {
            room_id: "room-alpha".to_owned(),
            epoch: 4,
            head_seq: 18,
            presence: vec!["alice".to_owned(), "bob".to_owned()],
            resume_token: vec![0xCA, 0xFE],
        },
    })?;
    let applied = client.apply_frame(&snap)?;
    assert_eq!(applied.message.room_id(), "room-alpha");
    assert_eq!(client.epoch(), 4);
    assert_eq!(client.head_seq(), 18);
    assert_eq!(client.presence().len(), 2);
    assert_eq!(client.resume_token(), Some(&[0xCA, 0xFE][..]));

    assert_eq!(
        client.unsubscribe(dev, "room-beta", 1_004),
        Err(ThinError::WrongRoom)
    );

    let unsub_bytes = client.unsubscribe(dev, "room-alpha", 1_005)?;
    assert!(unsub_bytes.len() <= THIN_MAX_FRAME_BYTES);
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);
    assert!(client.presence().is_empty());
    assert_eq!(client.resume_token(), None);

    let resub = client.subscribe(dev, "room-beta", 1_006)?;
    assert_eq!(decode_thin_frame(&resub)?.message.room_id(), "room-beta");
    Ok(())
}

#[test]
fn thin_client_presence_delta_rolls_back_atomically_and_blocks_regression() -> TestResult {
    let mut client = ThinClient::new();
    let dev = sample_sender(0x31);
    let host = sample_sender(0x32);
    client.subscribe(dev, "lobby", 2_000)?;

    let full_presence: Vec<String> = (0..THIN_MAX_PRESENCE_ITEMS)
        .map(|idx| format!("peer-{idx:02}"))
        .collect();
    let snap = encode_thin_frame(&ThinFrame {
        sender: host,
        recipient: None,
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 2_001,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::SnapshotJoin {
            room_id: "lobby".to_owned(),
            epoch: 2,
            head_seq: 10,
            presence: full_presence,
            resume_token: vec![0x01, 0x02],
        },
    })?;
    client.apply_frame(&snap)?;

    // Removing one member and adding two overflows THIN_MAX_PRESENCE_ITEMS -> atomic rollback.
    let overflow_delta = encode_thin_frame(&ThinFrame {
        sender: host,
        recipient: None,
        stream_id: 1,
        sequence: 2,
        timestamp_ms: 2_002,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::PresenceDelta {
            room_id: "lobby".to_owned(),
            epoch: 2,
            seq: 11,
            joined: vec!["new-a".to_owned(), "new-b".to_owned()],
            left: vec!["peer-00".to_owned()],
            sync_state: ThinSyncState::Live as u8,
        },
    })?;
    assert_eq!(
        client.apply_frame(&overflow_delta),
        Err(ThinError::PresenceFull)
    );
    assert!(client.presence().contains("peer-00"));
    assert!(!client.presence().contains("new-a"));
    assert_eq!(client.head_seq(), 10);

    // Same-epoch regression is rejected; newer epoch resets head_seq cleanly.
    let regress = encode_thin_frame(&ThinFrame {
        sender: host,
        recipient: None,
        stream_id: 1,
        sequence: 3,
        timestamp_ms: 2_003,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 2,
            head_seq: 9,
            sync_state: ThinSyncState::Live as u8,
        },
    })?;
    assert_eq!(
        client.apply_frame(&regress),
        Err(ThinError::SequenceRegression)
    );

    let bumped = encode_thin_frame(&ThinFrame {
        sender: host,
        recipient: None,
        stream_id: 1,
        sequence: 4,
        timestamp_ms: 2_004,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Stale,
        message: ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 3,
            head_seq: 1,
            sync_state: ThinSyncState::Stale as u8,
        },
    })?;
    client.apply_frame(&bumped)?;
    assert_eq!((client.epoch(), client.head_seq()), (3, 1));
    Ok(())
}

#[test]
fn thin_client_display_strip_budget_resets_across_frame_ids_and_correlates_confirm() -> TestResult {
    let mut client = ThinClient::new();
    let dev = sample_sender(0x41);
    let host = sample_sender(0x42);
    client.subscribe(dev, "display-room", 3_000)?;

    let strip_bytes = 768_usize;
    let max_strips = ESP32_MAX_FRAME_RAM_STRIP_BYTES / strip_bytes;
    for idx in 0..max_strips {
        let strip_idx = u16::try_from(idx)?;
        let strip = encode_thin_frame(&ThinFrame {
            sender: host,
            recipient: None,
            stream_id: 1,
            sequence: 10 + u64::from(strip_idx),
            timestamp_ms: 3_001 + u64::from(strip_idx),
            qos: ThinQos::PresenceBestEffort,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::DisplayStrip {
                room_id: "display-room".to_owned(),
                frame_id: 1,
                strip_index: strip_idx,
                strip_count: u16::try_from(max_strips + 1)?,
                y_offset: strip_idx,
                width: 384,
                height: 1,
                rgb565_bytes: vec![0x55; strip_bytes],
            },
        })?;
        client.apply_frame(&strip)?;
    }

    // One extra strip on the same frame_id exceeds ESP32_MAX_FRAME_RAM_STRIP_BYTES.
    let overflow = encode_thin_frame(&ThinFrame {
        sender: host,
        recipient: None,
        stream_id: 1,
        sequence: 99,
        timestamp_ms: 3_050,
        qos: ThinQos::PresenceBestEffort,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::DisplayStrip {
            room_id: "display-room".to_owned(),
            frame_id: 1,
            strip_index: u16::try_from(max_strips)?,
            strip_count: u16::try_from(max_strips + 1)?,
            y_offset: u16::try_from(max_strips)?,
            width: 384,
            height: 1,
            rgb565_bytes: vec![0x66; strip_bytes],
        },
    })?;
    assert_eq!(
        client.apply_frame(&overflow),
        Err(ThinError::DisplayBudgetExceeded)
    );

    // Switching to frame_id = 2 resets the per-frame RAM accumulator cleanly.
    let next_frame = encode_thin_frame(&ThinFrame {
        sender: host,
        recipient: None,
        stream_id: 1,
        sequence: 100,
        timestamp_ms: 3_051,
        qos: ThinQos::PresenceBestEffort,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::DisplayStrip {
            room_id: "display-room".to_owned(),
            frame_id: 2,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 384,
            height: 1,
            rgb565_bytes: vec![0x77; strip_bytes],
        },
    })?;
    client.apply_frame(&next_frame)?;

    let (c1, b1) = client.build_confirm_act(dev, "door-form", "approve", 3_100)?;
    let (c2, b2) = client.build_confirm_act(dev, "door-form", "cancel", 3_101)?;
    assert!(c2 > c1);
    assert!(b1.len() <= THIN_MAX_FRAME_BYTES);
    assert!(b2.len() <= THIN_MAX_FRAME_BYTES);
    Ok(())
}
