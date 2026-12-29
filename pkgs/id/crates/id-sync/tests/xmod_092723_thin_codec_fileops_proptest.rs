//! Property-based tests for `id_sync::thin_codec` and `id_sync::fileops`.
//!
//! Run ID: `20261223-092723` (Rank 1 slice `thin_codec_fileops`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn arb_thin_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_short_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}"
}

fn arb_safe_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

proptest! {
    #[test]
    fn thin_subscribe_room_roundtrip_preserves_header_metadata_and_payload(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in arb_short_ident(),
        resume_token in prop::option::of(prop::collection::vec(any::<u8>(), 0..=32)),
    ) {
        let msg = ThinMessage::SubscribeRoom {
            room_id: room_id.clone(),
            resume_token,
        };
        let encoded = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        ).map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;

        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;

        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(decoded, msg);
    }

    #[test]
    fn thin_confirm_act_and_journal_head_roundtrip_and_reject_bulk_backfill(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in arb_short_ident(),
        form_id in arb_short_ident(),
        action_id in arb_short_ident(),
        correlation_seq in any::<u64>(),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
    ) {
        let confirm = ThinMessage::ConfirmAct {
            room_id: room_id.clone(),
            correlation_seq,
            form_id,
            action_id,
        };
        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &confirm,
        );
        prop_assert!(matches!(bulk_err, Err(ThinCodecError::Invalid(_))));

        let encoded_confirm = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &confirm,
        ).map_err(|err| TestCaseError::fail(format!("confirm encode failed: {err}")))?;
        let (_, _, decoded_confirm) = decode_thin_frame(&encoded_confirm)
            .map_err(|err| TestCaseError::fail(format!("confirm decode failed: {err}")))?;
        prop_assert_eq!(decoded_confirm, confirm);

        let head = ThinMessage::JournalHead {
            room_id,
            epoch,
            head_seq,
            sync_state: sync_state.wire(),
        };
        let encoded_head = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &head,
        ).map_err(|err| TestCaseError::fail(format!("head encode failed: {err}")))?;
        let (_, _, decoded_head) = decode_thin_frame(&encoded_head)
            .map_err(|err| TestCaseError::fail(format!("head decode failed: {err}")))?;
        prop_assert_eq!(decoded_head, head);
    }

    #[test]
    fn thin_decode_rejects_oversized_and_trailing_bytes(
        sender in any::<[u8; 32]>(),
        room_id in arb_short_ident(),
        extra_len in 1usize..=64usize,
        extra_byte in any::<u8>(),
    ) {
        let oversized = vec![extra_byte; THIN_MAX_FRAME_BYTES + extra_len];
        let over_err = decode_thin_frame(&oversized);
        prop_assert!(matches!(over_err, Err(ThinCodecError::Oversized(len)) if len == oversized.len()));

        let msg = ThinMessage::SubscribeRoom {
            room_id,
            resume_token: None,
        };
        let mut with_trailing = encode_thin_frame(
            sender,
            1,
            1,
            1_700_000_000_000,
            QosTier::ControlCritical,
            SyncState::Live,
            &msg,
        ).map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        with_trailing.push(extra_byte);
        let trailing_err = decode_thin_frame(&with_trailing);
        prop_assert!(trailing_err.is_err());
    }

    #[test]
    fn fileops_validate_name_and_archive_timestamp_contract(
        segments in prop::collection::vec(arb_safe_segment(), 1..=4),
        ts in any::<u64>(),
        non_digit_suffix in "[a-zA-Z_-]{1,12}",
        drive_letter in "[a-zA-Z]",
    ) {
        let valid_path = segments.join("/");
        prop_assert!(FileOps::validate_name(&valid_path).is_ok());
        prop_assert_eq!(archive_tag_timestamp(&valid_path), None);

        // Leading or trailing whitespace is refused, never trimmed.
        let leading_ws = format!(" {valid_path}");
        let trailing_ws = format!("{valid_path} ");
        prop_assert!(matches!(FileOps::validate_name(&leading_ws), Err(FileOpError::InvalidName(_))));
        prop_assert!(matches!(FileOps::validate_name(&trailing_ws), Err(FileOpError::InvalidName(_))));

        // Rooted, traversal, and Windows drive-prefixed paths are rejected.
        let rooted = format!("/{valid_path}");
        let traversal = format!("{valid_path}/../other");
        let win_drive = format!("{drive_letter}:{valid_path}");
        prop_assert!(matches!(FileOps::validate_name(&rooted), Err(FileOpError::InvalidName(_))));
        prop_assert!(matches!(FileOps::validate_name(&traversal), Err(FileOpError::InvalidName(_))));
        prop_assert!(matches!(FileOps::validate_name(&win_drive), Err(FileOpError::InvalidName(_))));

        // Reserved archive tag names parse their u64 timestamp and are rejected by validate_name.
        let archive_name = format!("{valid_path}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&archive_name), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&archive_name),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        // Non-numeric `.archive.<suffix>` lookalikes remain valid user file names.
        let lookalike = format!("{valid_path}.archive.{non_digit_suffix}");
        prop_assert_eq!(archive_tag_timestamp(&lookalike), None);
        prop_assert!(FileOps::validate_name(&lookalike).is_ok());
    }

    #[test]
    fn fileops_empty_and_blob_missing_message_detection(
        spaces in "[ \t\r\n]{0,16}",
        prefix in "[a-zA-Z0-9 _:.-]{0,32}",
        suffix in "[a-zA-Z0-9 _:.-]{0,32}",
    ) {
        prop_assert!(matches!(FileOps::validate_name(&spaces), Err(FileOpError::EmptyName)));
        let msg = format!("{prefix}is not present in the store{suffix}");
        prop_assert!(is_blob_missing_message(&msg));
    }
}
