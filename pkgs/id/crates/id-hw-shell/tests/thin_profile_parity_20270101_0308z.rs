//! Integration tests for `id-hw-shell` F13.1 shell contract metadata and
//! `WireProfile::Thin` codec roundtrips, idempotent presence folding, and epoch
//! transition handling (Refs #10929, #28004, #27689).

use id_hw_shell::thin_profile::{
    THIN_MAX_FRAME_BYTES, ThinClient, ThinError, ThinFrame, ThinMessage, ThinQos, ThinSyncState,
    decode_thin_frame, encode_thin_frame,
};
use id_hw_shell::{CONTRACT_NAME, CONTRACT_VERSION, HwShell, capability_statement};

fn build_host_frame(
    sequence: u64,
    sync_state: ThinSyncState,
    message: ThinMessage,
) -> Result<Vec<u8>, ThinError> {
    let frame = ThinFrame {
        sender: [0xbb; 32],
        recipient: Some([0x22; 32]),
        stream_id: 7,
        sequence,
        timestamp_ms: 25_000 + sequence,
        qos: ThinQos::ControlCritical,
        sync_state,
        message,
    };
    encode_thin_frame(&frame)
}

#[test]
fn thin_frame_roundtrip_preserves_metadata_across_messages_and_rejects_truncation()
-> Result<(), ThinError> {
    let samples = [
        (
            1_u64,
            ThinSyncState::Live,
            ThinMessage::SnapshotJoin {
                room_id: "room/parity".to_owned(),
                epoch: 1,
                head_seq: 42,
                presence: vec!["alice".to_owned(), "bob".to_owned()],
                resume_token: vec![1, 2, 3, 4],
            },
        ),
        (
            2_u64,
            ThinSyncState::Stale,
            ThinMessage::JournalHead {
                room_id: "room/parity".to_owned(),
                epoch: 1,
                head_seq: 43,
                sync_state: 1,
            },
        ),
        (
            3_u64,
            ThinSyncState::Live,
            ThinMessage::PresenceDelta {
                room_id: "room/parity".to_owned(),
                epoch: 1,
                seq: 44,
                joined: vec!["carol".to_owned()],
                left: vec!["bob".to_owned()],
                sync_state: 0,
            },
        ),
        (
            4_u64,
            ThinSyncState::Live,
            ThinMessage::ConfirmAct {
                room_id: "room/parity".to_owned(),
                correlation_seq: 4,
                form_id: "confirm-deploy".to_owned(),
                action_id: "proceed".to_owned(),
            },
        ),
    ];

    for (seq, sync_state, message) in samples {
        let encoded = build_host_frame(seq, sync_state, message.clone())?;
        assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);
        assert!(!encoded.is_empty());

        let decoded = decode_thin_frame(&encoded)?;
        assert_eq!(decoded.sender, [0xbb; 32]);
        assert_eq!(decoded.recipient, Some([0x22; 32]));
        assert_eq!(decoded.stream_id, 7);
        assert_eq!(decoded.sequence, seq);
        assert_eq!(decoded.timestamp_ms, 25_000 + seq);
        assert_eq!(decoded.qos, ThinQos::ControlCritical);
        assert_eq!(decoded.sync_state, sync_state);
        assert_eq!(decoded.message, message);

        // Truncated wire frames must fail decoding cleanly.
        let truncated = &encoded[..encoded.len() / 2];
        assert!(decode_thin_frame(truncated).is_err());
    }

    assert!(decode_thin_frame(&[]).is_err());
    Ok(())
}

#[test]
fn thin_client_folds_idempotent_presence_deltas_and_advances_epochs_cleanly()
-> Result<(), ThinError> {
    let device = [0x22_u8; 32];
    let mut client = ThinClient::new();

    let _ = client.subscribe(device, "room/fleet", 5_000)?;

    let snap = build_host_frame(
        1,
        ThinSyncState::Live,
        ThinMessage::SnapshotJoin {
            room_id: "room/fleet".to_owned(),
            epoch: 4,
            head_seq: 100,
            presence: vec!["node-a".to_owned(), "node-b".to_owned()],
            resume_token: vec![0xca, 0xfe],
        },
    )?;
    let _ = client.apply_frame(&snap)?;
    assert_eq!(client.epoch(), 4);
    assert_eq!(client.head_seq(), 100);
    assert_eq!(client.resume_token(), Some([0xca, 0xfe].as_slice()));

    // Idempotent delta: re-joining an existing member and leaving an absent member
    // must advance head_seq without corrupting the presence set.
    let idempotent_delta = build_host_frame(
        2,
        ThinSyncState::Live,
        ThinMessage::PresenceDelta {
            room_id: "room/fleet".to_owned(),
            epoch: 4,
            seq: 101,
            joined: vec!["node-a".to_owned(), "node-c".to_owned()],
            left: vec!["node-missing".to_owned()],
            sync_state: 0,
        },
    )?;
    let _ = client.apply_frame(&idempotent_delta)?;
    assert_eq!(client.head_seq(), 101);
    assert!(client.presence().contains("node-a"));
    assert!(client.presence().contains("node-b"));
    assert!(client.presence().contains("node-c"));

    // Regressing sequence within the same epoch is rejected.
    let regressed = build_host_frame(
        3,
        ThinSyncState::Live,
        ThinMessage::JournalHead {
            room_id: "room/fleet".to_owned(),
            epoch: 4,
            head_seq: 100,
            sync_state: 0,
        },
    )?;
    assert_eq!(
        client.apply_frame(&regressed),
        Err(ThinError::SequenceRegression)
    );

    // Advancing to epoch 5 resets head_seq cleanly while ConfirmAct stays monotonic.
    let next_epoch = build_host_frame(
        4,
        ThinSyncState::Stale,
        ThinMessage::JournalHead {
            room_id: "room/fleet".to_owned(),
            epoch: 5,
            head_seq: 1,
            sync_state: 1,
        },
    )?;
    let _ = client.apply_frame(&next_epoch)?;
    assert_eq!(client.epoch(), 5);
    assert_eq!(client.head_seq(), 1);

    let (c1, frame1) = client.build_confirm_act(device, "f-1", "ok", 5_100)?;
    let (c2, frame2) = client.build_confirm_act(device, "f-1", "retry", 5_200)?;
    assert!(c2 > c1);
    assert!(frame1.len() <= THIN_MAX_FRAME_BYTES);
    assert!(frame2.len() <= THIN_MAX_FRAME_BYTES);
    Ok(())
}

#[test]
fn hw_shell_contract_metadata_and_initial_resume_fallback_hold() -> Result<(), String> {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let cap = capability_statement();
    assert!(cap.is_object());

    let mut shell = HwShell::new();
    assert_eq!(shell.head(), 0);
    assert!(shell.presence().is_empty());
    assert!(!shell.diverged());
    assert!(shell.last_status().is_none());
    assert!(shell.choice().is_none());

    let join = shell
        .join_frame("cap-token-0308z")
        .map_err(|err| format!("join_frame failed: {err}"))?;
    let resume = shell
        .resume_frame("cap-token-0308z")
        .map_err(|err| format!("resume_frame failed: {err}"))?;

    assert_eq!(join.get("type").and_then(|v| v.as_str()), Some("join"));
    assert_eq!(
        join.get("capability").and_then(|v| v.as_str()),
        Some("cap-token-0308z")
    );
    assert_eq!(resume, join);
    Ok(())
}
