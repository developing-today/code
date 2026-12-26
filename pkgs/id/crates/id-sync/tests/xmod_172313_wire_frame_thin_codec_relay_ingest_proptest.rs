//! Cross-module property-based tests for `wire_frame`, `thin_codec`,
//! and `relay_ingest` (Run 20261224-172313).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::carrier::{CarrierClass, unwrap as unwrap_carrier, wrap as wrap_carrier};
use id_sync::wire_frame::{FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn wire_frame_canonical_roundtrip_extensions_and_all_carriers(
        kind_idx in 0u16..7,
        minor in any::<u16>(),
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_kind in 1u16..=u16::MAX,
        ext_val in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let kind = FrameKind::from_wire(kind_idx).expect("known kind");
        prop_assert_eq!(kind.wire(), kind_idx);

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor,
            kind: kind.wire(),
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(ext_kind, ext_val.clone())],
            payload,
        };

        let encoded = frame.encode().expect("encode valid frame");
        let decoded = FrameV1::decode(&encoded).expect("decode valid frame");
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.endpoint_kind().expect("known kind"), kind);
        prop_assert_eq!(decoded.extension(ext_kind).expect("ext lookup"), Some(ext_val.as_slice()));

        // Trailing bytes rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0x42);
        prop_assert_eq!(FrameV1::decode(&with_trailing), Err(FrameError::Trailing(1)));

        // Reserved extension 0x0000 rejected.
        let mut reserved = frame;
        reserved.extensions.push((0, vec![1]));
        prop_assert_eq!(reserved.encode(), Err(FrameError::ReservedExtension));

        // All four carrier classes round-trip exact bytes.
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = wrap_carrier(class, &encoded).expect("carrier wrap");
            let unwrapped = unwrap_carrier(class, &wrapped).expect("carrier unwrap");
            prop_assert_eq!(unwrapped, encoded.clone());
        }
    }

    #[test]
    fn thin_codec_roundtrip_bulk_backfill_refusal_and_oversized_cap(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in "[a-z0-9_-]{1,20}",
        resume_token in prop::option::of(prop::collection::vec(any::<u8>(), 0..=24)),
        extra in 1usize..128,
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
        )
        .expect("thin encode");
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&encoded).expect("thin decode");
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(&decoded, &msg);

        // BulkBackfill is forbidden on Thin profile.
        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &decoded,
        );
        prop_assert!(matches!(bulk_err, Err(ThinCodecError::Invalid(_))), "expected Err(ThinCodecError::Invalid)");

        // Frames exceeding THIN_MAX_FRAME_BYTES are rejected before parsing.
        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + extra];
        prop_assert!(matches!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(_))
        ), "expected Err(ThinCodecError::Oversized)");
    }

    #[test]
    fn relay_ingest_metrics_totals_bps_bounds_and_saturating_deltas(
        f1 in any::<u64>(),
        d1 in any::<u64>(),
        dr1 in any::<u64>(),
        br1 in any::<u64>(),
        gr1 in any::<u64>(),
        f2 in any::<u64>(),
        d2 in any::<u64>(),
        dr2 in any::<u64>(),
        br2 in any::<u64>(),
        gr2 in any::<u64>(),
    ) {
        prop_assert!(!CHAINED_RELAY_ALPN.is_empty());

        let m1 = RelayIngestMetrics {
            forwarded: f1,
            duplicates: d1,
            decode_refused: dr1,
            boundary_refused: br1,
            gate_refused: gr1,
        };
        let m2 = RelayIngestMetrics {
            forwarded: f2,
            duplicates: d2,
            decode_refused: dr2,
            boundary_refused: br2,
            gate_refused: gr2,
        };

        prop_assert_eq!(
            m1.is_empty(),
            f1 == 0 && d1 == 0 && dr1 == 0 && br1 == 0 && gr1 == 0
        );
        prop_assert!(m1.acceptance_rate_bps() <= 10_000);
        prop_assert!(m1.refusal_rate_bps() <= 10_000);
        if m1.is_empty() {
            prop_assert_eq!(m1.acceptance_rate_bps(), 0);
            prop_assert_eq!(m1.refusal_rate_bps(), 0);
        }

        prop_assert!(m1.delta_since(&m1).is_empty());
        let delta = m2.delta_since(&m1);
        prop_assert_eq!(delta.forwarded, f2.saturating_sub(f1));
        prop_assert_eq!(delta.duplicates, d2.saturating_sub(d1));
        prop_assert_eq!(delta.decode_refused, dr2.saturating_sub(dr1));
        prop_assert_eq!(delta.boundary_refused, br2.saturating_sub(br1));
        prop_assert_eq!(delta.gate_refused, gr2.saturating_sub(gr1));
    }
}
