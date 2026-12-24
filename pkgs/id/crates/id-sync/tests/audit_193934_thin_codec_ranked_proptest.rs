//! Audit property-based tests for `thin_codec` and `protocol::ranked`
//! (Run 63, `20261224-193934`, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::protocol::match_kind;
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use iroh_blobs::{BlobFormat, Hash};
use iroh_blobs::api::tags::TagInfo;
use proptest::prelude::*;

fn make_tag(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn thin_codec_roundtrips_supported_messages_and_rejects_bulk_trailing_oversized(
        sender in prop::array::uniform32(any::<u8>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos_idx in 0_u8..3,
        sync_idx in 0_u8..3,
        msg_kind in 0_u8..3,
        room_id in "[a-z0-9_-]{1,20}",
        token in prop::option::of(prop::collection::vec(any::<u8>(), 0..16)),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        extra_tail in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let qos = match qos_idx {
            0 => QosTier::ControlCritical,
            1 => QosTier::StateReliable,
            _ => QosTier::PresenceBestEffort,
        };
        let sync_state = match sync_idx {
            0 => SyncState::Live,
            1 => SyncState::Stale,
            _ => SyncState::OfflineAuthored,
        };
        let msg = match msg_kind {
            0 => ThinMessage::SubscribeRoom {
                room_id: room_id.clone(),
                resume_token: token,
            },
            1 => ThinMessage::ConfirmAct {
                room_id: room_id.clone(),
                correlation_seq: sequence,
                form_id: "form-a".to_owned(),
                action_id: "act-b".to_owned(),
            },
            _ => ThinMessage::JournalHead {
                room_id: room_id.clone(),
                epoch,
                head_seq,
                sync_state: sync_state.wire(),
            },
        };

        // BulkBackfill QoS is unconditionally forbidden by the thin profile.
        prop_assert!(matches!(
            encode_thin_frame(sender, stream_id, sequence, timestamp_ms, QosTier::BulkBackfill, sync_state, &msg),
            Err(ThinCodecError::Invalid(_))
        ));

        let encoded = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg).unwrap();
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded_msg) = decode_thin_frame(&encoded).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(decoded_msg, msg);

        // Appending trailing bytes must fail (Trailing or Oversized).
        let mut with_tail = encoded.clone();
        with_tail.extend_from_slice(&extra_tail);
        prop_assert!(decode_thin_frame(&with_tail).is_err());

        // Oversized buffer > THIN_MAX_FRAME_BYTES must be rejected as Oversized.
        let oversized = vec![0xAA_u8; THIN_MAX_FRAME_BYTES + 1];
        prop_assert!(matches!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(len)) if len == THIN_MAX_FRAME_BYTES + 1
        ));
    }

    #[test]
    fn ranked_find_window_bounds_and_multi_exclude_match_oracle(
        entries in prop::collection::vec((0_usize..6, any::<u8>()), 0..80),
        prefer_name in any::<bool>(),
        window_limit in 0_u32..24,
        over_limit in 1_u32..100,
    ) {
        // Window exceeding MAX_FIND_ROWS must be rejected up front.
        prop_assert!(RankedFind::new("k", prefer_name, Some(FindWindow::First(MAX_FIND_ROWS + over_limit)), &[]).is_err());
        prop_assert!(RankedFind::new("k", prefer_name, Some(FindWindow::Last(MAX_FIND_ROWS + over_limit)), &[]).is_err());

        let vocab = ["k", "key", "a-key", "SKIP-key", "other", "KEY-2"];
        let excludes = vec!["skip".to_owned()];

        let mut oracle = Vec::new();
        for &(idx, hb) in &entries {
            let raw_name = vocab[idx];
            let lower = raw_name.to_lowercase();
            let hash_str = Hash::from_bytes([hb; 32]).to_string();
            let name_m = match_kind(&lower, "k");
            let kind = match name_m.or_else(|| match_kind(&hash_str, "k")) {
                Some(k) => k,
                None => continue,
            };
            if lower.contains("skip") || hash_str.contains("skip") {
                continue;
            }
            let is_hash = name_m.is_none();
            oracle.push((kind, is_hash, raw_name, hb));
        }
        oracle.sort_by_key(|(kind, is_hash, _, _)| (*kind, *is_hash == prefer_name));

        for window in [
            None,
            Some(FindWindow::Count),
            Some(FindWindow::First(window_limit)),
            Some(FindWindow::Last(window_limit)),
        ] {
            let mut rf = RankedFind::new("K", prefer_name, window, &excludes).unwrap();
            for &(idx, hb) in &entries {
                rf.push(make_tag(vocab[idx], hb)).unwrap();
            }
            let (total, rows) = rf.finish();
            prop_assert_eq!(total, oracle.len() as u64);

            let expected = match window {
                None => &oracle[..],
                Some(FindWindow::Count) => &oracle[..0],
                Some(FindWindow::First(n)) => &oracle[..oracle.len().min(n as usize)],
                Some(FindWindow::Last(n)) => &oracle[oracle.len().saturating_sub(n as usize)..],
            };
            let actual: Vec<_> = rows
                .iter()
                .map(|m| (m.kind, m.is_hash_match, m.name.as_str(), m.hash.as_bytes()[0]))
                .collect();
            prop_assert_eq!(actual.as_slice(), expected);
        }
    }
}
