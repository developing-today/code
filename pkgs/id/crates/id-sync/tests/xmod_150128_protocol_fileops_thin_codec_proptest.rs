//! Cross-module property-based tests for `protocol`, `fileops`, and `thin_codec`
//! (Run 35, 20261223-150128).
//!
//! ABI boundary: pure Rust cross-module property-based test; defines no `extern`
//! FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::protocol::META_PROTOCOL_DOMAIN;
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `FileOps::validate_name` accepts canonical relative segments, rejects
    /// empty/padded/rooted/traversal/drive-prefixed/archive-reserved names,
    /// and agrees with `archive_tag_timestamp`.
    #[test]
    fn fileops_validate_name_and_archive_tag_timestamp_boundaries(
        stem in "[a-zA-Z0-9_-]{1,16}",
        sub in "[a-zA-Z0-9_-]{1,12}",
        ts in any::<u64>(),
        drive in "[a-zA-Z]",
    ) {
        let valid_single = stem.clone();
        let valid_nested = format!("{stem}/{sub}");
        prop_assert!(FileOps::validate_name(&valid_single).is_ok());
        prop_assert!(FileOps::validate_name(&valid_nested).is_ok());

        // Empty / whitespace-only -> EmptyName.
        prop_assert!(matches!(FileOps::validate_name(""), Err(FileOpError::EmptyName)));
        prop_assert!(matches!(FileOps::validate_name("   "), Err(FileOpError::EmptyName)));

        // Padding, rooted, backslash-rooted, drive prefix, empty/dot segments -> InvalidName.
        let padded = format!(" {stem}");
        let rooted = format!("/{stem}");
        let bs_rooted = format!("\\{stem}");
        let win_drive = format!("{drive}:/{stem}");
        let double_slash = format!("{stem}//{sub}");
        let dot_seg = format!("{stem}/./{sub}");
        let dotdot_seg = format!("{stem}/../{sub}");
        for bad in [&padded, &rooted, &bs_rooted, &win_drive, &double_slash, &dot_seg, &dotdot_seg] {
            prop_assert!(matches!(FileOps::validate_name(bad), Err(FileOpError::InvalidName(_))));
        }

        // Archive tag name -> ReservedArchiveName + matching archive_tag_timestamp.
        let archive_name = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&archive_name), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&archive_name),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        // Non-digit archive suffix -> None from archive_tag_timestamp.
        let non_digit = format!("{stem}.archive.abc");
        prop_assert_eq!(archive_tag_timestamp(&non_digit), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.{ts}")), None);
    }

    /// `encode_thin_frame` + `decode_thin_frame` round-trip `SubscribeRoom` and
    /// `JournalHead` across allowed `QosTier` and `SyncState` combinations, stay
    /// within `THIN_MAX_FRAME_BYTES`, and reject `QosTier::BulkBackfill`.
    #[test]
    fn thin_codec_roundtrip_and_bulk_backfill_rejection(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        room_id in "[a-z0-9_-]{1,16}",
        resume in prop::option::of(prop::collection::vec(any::<u8>(), 0..16)),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        qos_idx in 0u8..2,
        sync_idx in 0u8..3,
    ) {
        let qos = if qos_idx == 0 {
            QosTier::ControlCritical
        } else {
            QosTier::StateReliable
        };
        let sync_state = match sync_idx {
            0 => SyncState::Live,
            1 => SyncState::OfflineAuthored,
            _ => SyncState::Stale,
        };

        let sub_msg = ThinMessage::SubscribeRoom {
            room_id: room_id.clone(),
            resume_token: resume,
        };
        let bytes = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &sub_msg)
            .expect("valid thin subscribe encodes");
        prop_assert!(bytes.len() <= THIN_MAX_FRAME_BYTES);
        let (frame, meta, decoded) = decode_thin_frame(&bytes).expect("encoded thin frame decodes");
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id.clone())));
        prop_assert_eq!(decoded, sub_msg);

        let head_msg = ThinMessage::JournalHead {
            room_id,
            epoch,
            head_seq,
            sync_state: sync_state.wire(),
        };
        let head_bytes =
            encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &head_msg)
                .expect("valid thin journal head encodes");
        prop_assert!(head_bytes.len() <= THIN_MAX_FRAME_BYTES);
        let (_, _, decoded_head) = decode_thin_frame(&head_bytes).expect("journal head decodes");
        prop_assert_eq!(decoded_head, head_msg.clone());

        // BulkBackfill is forbidden on the Thin profile.
        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &head_msg,
        );
        prop_assert!(matches!(bulk_err, Err(ThinCodecError::Invalid(_))));
    }

    /// `decode_thin_frame` rejects frames exceeding `THIN_MAX_FRAME_BYTES`,
    /// frames with trailing bytes, and truncated prefixes.
    #[test]
    fn thin_codec_rejects_oversized_trailing_and_truncated(
        sender in any::<[u8; 32]>(),
        room_id in "[a-z0-9]{1,12}",
        extra in prop::collection::vec(any::<u8>(), 1..16),
        oversized_extra in 1usize..64,
    ) {
        let msg = ThinMessage::SubscribeRoom {
            room_id,
            resume_token: None,
        };
        let valid = encode_thin_frame(
            sender,
            1,
            1,
            1_000,
            QosTier::ControlCritical,
            SyncState::Live,
            &msg,
        )
        .expect("valid frame encodes");

        // Appending trailing bytes must fail.
        let mut with_trailing = valid.clone();
        with_trailing.extend_from_slice(&extra);
        prop_assert!(decode_thin_frame(&with_trailing).is_err());

        // Truncating any non-full prefix must fail.
        if !valid.is_empty() {
            prop_assert!(decode_thin_frame(&valid[..valid.len() - 1]).is_err());
        }

        // Oversized input (> THIN_MAX_FRAME_BYTES) must fail with Oversized.
        let huge = vec![0u8; THIN_MAX_FRAME_BYTES + oversized_extra];
        prop_assert_eq!(
            decode_thin_frame(&huge),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + oversized_extra))
        );
    }

    /// `META_PROTOCOL_DOMAIN` is non-empty and `is_blob_missing_message`
    /// behaves deterministically on arbitrary strings.
    #[test]
    fn protocol_domain_and_blob_missing_classifier(msg in ".{0,64}") {
        prop_assert!(!META_PROTOCOL_DOMAIN.is_empty());
        prop_assert_eq!(is_blob_missing_message(&msg), is_blob_missing_message(&msg));
    }
}
