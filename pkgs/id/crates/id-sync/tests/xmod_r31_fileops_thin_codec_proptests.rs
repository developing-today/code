//! Property-based tests for `fileops` and `thin_codec` (Run 31).

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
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
        Just(SyncState::OfflineAuthored),
        Just(SyncState::Stale),
    ]
}

proptest! {
    #[test]
    fn fileops_archive_tag_timestamp_roundtrips_and_validate_name_rejects_archives(
        stem in "[a-z0-9_-]{1,24}",
        ts in any::<u64>()
    ) {
        let archive_name = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&archive_name), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&archive_name),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        // Plain non-archive stem is accepted by validate_name and yields None for archive_tag_timestamp.
        prop_assert_eq!(archive_tag_timestamp(&stem), None);
        prop_assert!(FileOps::validate_name(&stem).is_ok());
    }

    #[test]
    fn fileops_validate_name_rejects_traversal_roots_and_padding(
        seg in "[a-z0-9_-]{1,16}"
    ) {
        prop_assert!(matches!(FileOps::validate_name(""), Err(FileOpError::EmptyName)));
        prop_assert!(matches!(FileOps::validate_name("   "), Err(FileOpError::EmptyName)));
        prop_assert!(matches!(
            FileOps::validate_name(&format!("/{seg}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{seg}/../other")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name(&format!(" {seg}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("C:{seg}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(!is_blob_missing_message(&seg));
    }

    #[test]
    fn thin_codec_subscribe_and_journal_head_roundtrip(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in "[a-z0-9_-]{1,20}",
        token in proptest::option::of(prop::collection::vec(any::<u8>(), 1..16)),
        epoch in any::<u64>(),
        head_seq in any::<u64>()
    ) {
        let sub = ThinMessage::SubscribeRoom {
            room_id: room_id.clone(),
            resume_token: token,
        };
        let encoded = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &sub,
        )
        .map_err(|err| TestCaseError::fail(format!("encode SubscribeRoom: {err:?}")))?;
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);
        let (frame, meta, decoded) = decode_thin_frame(&encoded).map_err(|err| TestCaseError::fail(format!("decode SubscribeRoom: {err:?}")))?;
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded, sub);

        let head = ThinMessage::JournalHead {
            room_id,
            epoch,
            head_seq,
            sync_state: sync_state.wire(),
        };
        let head_bytes = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &head,
        )
        .map_err(|err| TestCaseError::fail(format!("encode JournalHead: {err:?}")))?;
        let (_, _, decoded_head) = decode_thin_frame(&head_bytes).map_err(|err| TestCaseError::fail(format!("decode JournalHead: {err:?}")))?;
        prop_assert_eq!(decoded_head, head.clone());

        // BulkBackfill QoS is forbidden on the thin profile.
        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &head,
        );
        prop_assert!(matches!(bulk_err, Err(ThinCodecError::Invalid(_))));
    }

    #[test]
    fn thin_codec_rejects_oversized_frames(extra in 1usize..128) {
        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + extra];
        let err = decode_thin_frame(&oversized).expect_err("oversized thin frame must fail");
        prop_assert_eq!(err, ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + extra));
    }
}
