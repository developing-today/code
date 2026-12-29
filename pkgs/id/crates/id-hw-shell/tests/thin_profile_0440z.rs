//! Additive integration tests for `id_hw_shell::thin_profile` `ConfirmAct`
//! correlation and inbound `apply_frame` state machine folding (`S3.16`, `#27689`).

use id_hw_shell::thin_profile::{
    THIN_MAX_FRAME_BYTES, ThinClient, ThinError, ThinFrame, ThinMessage, ThinQos, ThinSyncState,
    decode_thin_frame, encode_thin_frame,
};

fn host_frame(
    sequence: u64,
    sync_state: ThinSyncState,
    message: ThinMessage,
) -> Result<Vec<u8>, ThinError> {
    let frame = ThinFrame {
        sender: [0xaa; 32],
        recipient: Some([0x11; 32]),
        stream_id: 1,
        sequence,
        timestamp_ms: 10_000 + sequence,
        qos: ThinQos::ControlCritical,
        sync_state,
        message,
    };
    encode_thin_frame(&frame)
}

#[test]
fn build_confirm_act_requires_subscription_and_increments_correlation() -> Result<(), ThinError> {
    let sender = [0x11u8; 32];
    let mut client = ThinClient::new();

    // Unsubscribed client must refuse ConfirmAct.
    assert_eq!(
        client.build_confirm_act(sender, "form-1", "approve", 1_000),
        Err(ThinError::NotSubscribed)
    );

    let _ = client.subscribe(sender, "room/ops", 1_001)?;

    let (corr1, bytes1) = client.build_confirm_act(sender, "form-1", "approve", 1_010)?;
    let (corr2, bytes2) = client.build_confirm_act(sender, "form-1", "cancel", 1_020)?;

    assert!(corr2 > corr1);
    assert!(bytes1.len() <= THIN_MAX_FRAME_BYTES);
    assert!(bytes2.len() <= THIN_MAX_FRAME_BYTES);

    let decoded1 = decode_thin_frame(&bytes1)?;
    assert_eq!(decoded1.sequence, corr1);
    assert_eq!(decoded1.qos, ThinQos::ControlCritical);
    assert_eq!(
        decoded1.message,
        ThinMessage::ConfirmAct {
            room_id: "room/ops".to_owned(),
            correlation_seq: corr1,
            form_id: "form-1".to_owned(),
            action_id: "approve".to_owned(),
        }
    );

    let decoded2 = decode_thin_frame(&bytes2)?;
    assert_eq!(decoded2.sequence, corr2);
    assert_eq!(
        decoded2.message,
        ThinMessage::ConfirmAct {
            room_id: "room/ops".to_owned(),
            correlation_seq: corr2,
            form_id: "form-1".to_owned(),
            action_id: "cancel".to_owned(),
        }
    );
    Ok(())
}

#[test]
fn apply_frame_folds_snapshot_presence_and_journal_head_with_guards() -> Result<(), ThinError> {
    let sender = [0x11u8; 32];
    let mut client = ThinClient::new();

    let snap_bytes = host_frame(
        1,
        ThinSyncState::Live,
        ThinMessage::SnapshotJoin {
            room_id: "room/alpha".to_owned(),
            epoch: 2,
            head_seq: 10,
            presence: vec!["alice".to_owned(), "bob".to_owned()],
            resume_token: vec![0xde, 0xad, 0xbe, 0xef],
        },
    )?;

    // Applying any frame before subscribing fails with NotSubscribed.
    assert_eq!(
        client.apply_frame(&snap_bytes),
        Err(ThinError::NotSubscribed)
    );

    let _ = client.subscribe(sender, "room/alpha", 2_000)?;

    // Frame addressed to another room fails with WrongRoom.
    let wrong_room_bytes = host_frame(
        2,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "room/beta".to_owned(),
            epoch: 2,
            head_seq: 11,
            sync_state: 0,
        },
    )?;
    assert_eq!(
        client.apply_frame(&wrong_room_bytes),
        Err(ThinError::WrongRoom)
    );

    // SnapshotJoin hydrates epoch, head_seq, presence, and resume_token.
    let _ = client.apply_frame(&snap_bytes)?;
    assert_eq!(client.epoch(), 2);
    assert_eq!(client.head_seq(), 10);
    assert_eq!(
        client.resume_token(),
        Some([0xde, 0xad, 0xbe, 0xef].as_slice())
    );
    assert!(client.presence().contains("alice"));
    assert!(client.presence().contains("bob"));

    // Regressing head_seq within the same epoch fails with SequenceRegression.
    let regressed_head = host_frame(
        3,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "room/alpha".to_owned(),
            epoch: 2,
            head_seq: 9,
            sync_state: 0,
        },
    )?;
    assert_eq!(
        client.apply_frame(&regressed_head),
        Err(ThinError::SequenceRegression)
    );

    // PresenceDelta with mismatched wire sync_state vs frame header sync_state is rejected.
    let mismatched_sync = host_frame(
        4,
        ThinSyncState::Live,
        ThinMessage::PresenceDelta {
            room_id: "room/alpha".to_owned(),
            epoch: 2,
            seq: 11,
            joined: vec!["carol".to_owned()],
            left: Vec::new(),
            sync_state: 1, // Stale != Live
        },
    )?;
    assert_eq!(
        client.apply_frame(&mismatched_sync),
        Err(ThinError::Invalid("sync_state mismatch"))
    );

    // Valid PresenceDelta removes bob, adds carol, and advances head_seq.
    let valid_delta = host_frame(
        5,
        ThinSyncState::Live,
        ThinMessage::PresenceDelta {
            room_id: "room/alpha".to_owned(),
            epoch: 2,
            seq: 12,
            joined: vec!["carol".to_owned()],
            left: vec!["bob".to_owned()],
            sync_state: 0,
        },
    )?;
    let _ = client.apply_frame(&valid_delta)?;
    assert_eq!(client.head_seq(), 12);
    assert!(client.presence().contains("alice"));
    assert!(!client.presence().contains("bob"));
    assert!(client.presence().contains("carol"));

    // JournalHead advancing to a new epoch resets sequence floor cleanly.
    let next_epoch = host_frame(
        6,
        ThinSyncState::Stale,
        ThinMessage::JournalHead {
            room_id: "room/alpha".to_owned(),
            epoch: 3,
            head_seq: 1,
            sync_state: 1,
        },
    )?;
    let _ = client.apply_frame(&next_epoch)?;
    assert_eq!(client.epoch(), 3);
    assert_eq!(client.head_seq(), 1);
    Ok(())
}
