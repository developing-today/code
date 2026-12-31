//! Additive `WireProfile::Thin` single-room client state machine & RAM-budget
//! contract tests for `id-hw-shell` (`Refs #27689`, `Refs #28004`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_hw_shell::thin_profile::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_PRESENCE_ITEMS, ThinClient,
    ThinError, ThinFrame, ThinMessage, ThinQos, ThinSyncState, decode_thin_frame,
    encode_thin_frame,
};

fn sender_key() -> [u8; 32] {
    [0x2a; 32]
}

fn make_frame(
    sequence: u64,
    qos: ThinQos,
    sync_state: ThinSyncState,
    message: ThinMessage,
) -> Vec<u8> {
    let frame = ThinFrame {
        sender: sender_key(),
        recipient: None,
        stream_id: 1,
        sequence,
        timestamp_ms: 1_700_000_000_000 + sequence,
        qos,
        sync_state,
        message,
    };
    let bytes = encode_thin_frame(&frame).expect("valid thin frame must encode");
    assert!(bytes.len() <= THIN_MAX_FRAME_BYTES);
    bytes
}

#[test]
fn unsubscribed_client_rejects_actions_and_enforces_single_room_occupancy() {
    let mut client = ThinClient::new();
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);

    assert_eq!(
        client.build_confirm_act(sender_key(), "f1", "ok", 100),
        Err(ThinError::NotSubscribed)
    );
    assert_eq!(
        client.unsubscribe(sender_key(), "lobby", 101),
        Err(ThinError::WrongRoom)
    );

    let sub_bytes = client
        .subscribe(sender_key(), "lobby", 102)
        .expect("initial subscribe must succeed");
    assert!(sub_bytes.len() <= THIN_MAX_FRAME_BYTES);
    let decoded = decode_thin_frame(&sub_bytes).expect("subscribe frame must decode");
    assert_eq!(decoded.message.room_id(), "lobby");
    assert_eq!(client.subscribed_room(), Some("lobby"));

    assert_eq!(
        client.subscribe(sender_key(), "other", 103),
        Err(ThinError::AlreadySubscribed)
    );

    let wrong_room = make_frame(
        2,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "other".to_owned(),
            epoch: 1,
            head_seq: 1,
            sync_state: ThinSyncState::Live.wire(),
        },
    );
    assert_eq!(client.apply_frame(&wrong_room), Err(ThinError::WrongRoom));
}

#[test]
fn epoch_and_sequence_monotonicity_rejects_regression_and_allows_epoch_bump() {
    let mut client = ThinClient::new();
    client
        .subscribe(sender_key(), "deck", 1000)
        .expect("subscribe must succeed");

    let snap = make_frame(
        1,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::SnapshotJoin {
            room_id: "deck".to_owned(),
            epoch: 2,
            head_seq: 10,
            presence: vec!["alice".to_owned()],
            resume_token: vec![1, 2, 3, 4],
        },
    );
    client.apply_frame(&snap).expect("snapshot must apply");
    assert_eq!(client.epoch(), 2);
    assert_eq!(client.head_seq(), 10);
    assert_eq!(client.resume_token(), Some(&[1u8, 2, 3, 4][..]));
    assert!(client.presence().contains("alice"));

    let same_epoch_regression = make_frame(
        2,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "deck".to_owned(),
            epoch: 2,
            head_seq: 9,
            sync_state: ThinSyncState::Live.wire(),
        },
    );
    assert_eq!(
        client.apply_frame(&same_epoch_regression),
        Err(ThinError::SequenceRegression)
    );
    assert_eq!(client.head_seq(), 10);

    let lower_epoch = make_frame(
        3,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "deck".to_owned(),
            epoch: 1,
            head_seq: 99,
            sync_state: ThinSyncState::Live.wire(),
        },
    );
    assert_eq!(
        client.apply_frame(&lower_epoch),
        Err(ThinError::SequenceRegression)
    );
    assert_eq!(client.epoch(), 2);

    let bumped_epoch = make_frame(
        4,
        ThinQos::StateReliable,
        ThinSyncState::Stale,
        ThinMessage::JournalHead {
            room_id: "deck".to_owned(),
            epoch: 3,
            head_seq: 1,
            sync_state: ThinSyncState::Stale.wire(),
        },
    );
    client
        .apply_frame(&bumped_epoch)
        .expect("epoch bump must allow sequence reset");
    assert_eq!(client.epoch(), 3);
    assert_eq!(client.head_seq(), 1);
}

#[test]
fn presence_cap_sync_state_mismatch_and_unsubscribe_reset_are_enforced() {
    let mut client = ThinClient::new();
    client
        .subscribe(sender_key(), "room-cap", 2000)
        .expect("subscribe must succeed");

    let mismatched_sync = make_frame(
        1,
        ThinQos::StateReliable,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "room-cap".to_owned(),
            epoch: 1,
            head_seq: 1,
            sync_state: ThinSyncState::Stale.wire(),
        },
    );
    assert_eq!(
        client.apply_frame(&mismatched_sync),
        Err(ThinError::Invalid("sync_state mismatch"))
    );

    for idx in 0..THIN_MAX_PRESENCE_ITEMS {
        let delta = make_frame(
            (idx as u64) + 2,
            ThinQos::PresenceBestEffort,
            ThinSyncState::Live,
            ThinMessage::PresenceDelta {
                room_id: "room-cap".to_owned(),
                epoch: 1,
                seq: (idx as u64) + 1,
                joined: vec![format!("u{idx}")],
                left: Vec::new(),
                sync_state: ThinSyncState::Live.wire(),
            },
        );
        client
            .apply_frame(&delta)
            .expect("presence below cap must apply");
    }
    assert_eq!(client.presence().len(), THIN_MAX_PRESENCE_ITEMS);

    let overflow_delta = make_frame(
        (THIN_MAX_PRESENCE_ITEMS as u64) + 10,
        ThinQos::PresenceBestEffort,
        ThinSyncState::Live,
        ThinMessage::PresenceDelta {
            room_id: "room-cap".to_owned(),
            epoch: 1,
            seq: (THIN_MAX_PRESENCE_ITEMS as u64) + 10,
            joined: vec!["overflow-peer".to_owned()],
            left: Vec::new(),
            sync_state: ThinSyncState::Live.wire(),
        },
    );
    assert_eq!(
        client.apply_frame(&overflow_delta),
        Err(ThinError::PresenceFull)
    );

    let (corr_seq, confirm_bytes) = client
        .build_confirm_act(sender_key(), "approve-form", "yes", 2500)
        .expect("confirm_act must succeed while subscribed");
    assert!(corr_seq >= 2);
    assert!(confirm_bytes.len() <= THIN_MAX_FRAME_BYTES);

    let unsub_bytes = client
        .unsubscribe(sender_key(), "room-cap", 2600)
        .expect("unsubscribe must succeed");
    assert!(unsub_bytes.len() <= THIN_MAX_FRAME_BYTES);
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);
    assert!(client.presence().is_empty());
    assert_eq!(client.resume_token(), None);
}

#[test]
fn display_strip_ram_budget_is_bounded_per_frame_and_resets_on_new_frame_id() {
    let mut client = ThinClient::new();
    client
        .subscribe(sender_key(), "oled", 3000)
        .expect("subscribe must succeed");

    // 24x16 RGB565 = 768 bytes per strip (matches THIN_MAX_DISPLAY_STRIP_BYTES).
    let strip_bytes = vec![0x55u8; 768];
    let max_strips = ESP32_MAX_FRAME_RAM_STRIP_BYTES / strip_bytes.len();
    let total_strips = u16::try_from(max_strips + 2).expect("strip count fits u16");

    for idx in 0..max_strips {
        let strip_idx = u16::try_from(idx).expect("index fits u16");
        let frame = make_frame(
            (idx as u64) + 1,
            ThinQos::PresenceBestEffort,
            ThinSyncState::Live,
            ThinMessage::DisplayStrip {
                room_id: "oled".to_owned(),
                frame_id: 7,
                strip_index: strip_idx,
                strip_count: total_strips,
                y_offset: strip_idx * 16,
                width: 24,
                height: 16,
                rgb565_bytes: strip_bytes.clone(),
            },
        );
        client
            .apply_frame(&frame)
            .expect("strips within ESP32 RAM budget must apply");
    }

    let over_budget_idx = u16::try_from(max_strips).expect("index fits u16");
    let over_budget = make_frame(
        100,
        ThinQos::PresenceBestEffort,
        ThinSyncState::Live,
        ThinMessage::DisplayStrip {
            room_id: "oled".to_owned(),
            frame_id: 7,
            strip_index: over_budget_idx,
            strip_count: total_strips,
            y_offset: over_budget_idx * 16,
            width: 24,
            height: 16,
            rgb565_bytes: strip_bytes.clone(),
        },
    );
    assert_eq!(
        client.apply_frame(&over_budget),
        Err(ThinError::DisplayBudgetExceeded)
    );

    // Switching to a new frame_id resets the per-frame RAM accumulator cleanly.
    let next_frame = make_frame(
        101,
        ThinQos::PresenceBestEffort,
        ThinSyncState::Live,
        ThinMessage::DisplayStrip {
            room_id: "oled".to_owned(),
            frame_id: 8,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 24,
            height: 16,
            rgb565_bytes: strip_bytes,
        },
    );
    client
        .apply_frame(&next_frame)
        .expect("new frame_id must reset display strip RAM budget");
}
