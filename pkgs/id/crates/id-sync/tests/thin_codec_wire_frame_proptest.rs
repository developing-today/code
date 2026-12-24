//! Property-based tests for `wire_frame` (including `wire_frame::carrier`)
//! and `thin_codec`.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::profile_negotiation::{QosTier, SyncState};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, ThinCodecError, ThinMessage, decode_thin_frame,
    encode_thin_frame,
};
use id_sync::wire_frame::carrier::{CarrierClass, unwrap, wrap};
use id_sync::wire_frame::{FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

proptest! {
    #[test]
    fn wire_frame_and_carrier_roundtrip_and_rejection_invariants(
        sender in any::<[u8; 32]>(),
        recipient in proptest::option::of(any::<[u8; 32]>()),
        kind_idx in 0u16..7,
        flags in any::<u8>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_type in 1u16..=u16::MAX,
        ext_val in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: kind_idx,
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(ext_type, ext_val.clone())],
            payload,
        };

        let encoded = frame.encode().unwrap();
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.clone(), frame.clone());
        prop_assert_eq!(decoded.endpoint_kind().unwrap(), FrameKind::from_wire(kind_idx).unwrap());
        prop_assert_eq!(decoded.extension(ext_type).unwrap(), Some(ext_val.as_slice()));

        // Trailing bytes are rejected
        let mut with_trailing = encoded.clone();
        with_trailing.push(0xAA);
        prop_assert_eq!(FrameV1::decode(&with_trailing), Err(FrameError::Trailing(1)));

        // Truncated bytes are rejected
        prop_assert!(matches!(
            FrameV1::decode(&encoded[..encoded.len() / 2]),
            Err(FrameError::Truncated | FrameError::Malformed(_))
        ));

        // Carrier Stream, Message, and Text roundtrip losslessly
        for class in [CarrierClass::Stream, CarrierClass::Message, CarrierClass::Text] {
            let wrapped = wrap(class, &encoded).unwrap();
            let unwrapped = unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(unwrapped, encoded.clone());
        }

        // Unsupported major fails closed at decode: production encode() no
        // longer validates the major (wire_frame.rs encode checks only
        // reserved extensions and size); decode rejects major != SCHEMA_MAJOR.
        let mut bad_major = frame.clone();
        bad_major.major = SCHEMA_MAJOR + 1;
        let bad_bytes = bad_major.encode().unwrap();
        prop_assert_eq!(FrameV1::decode(&bad_bytes), Err(FrameError::UnsupportedMajor(SCHEMA_MAJOR + 1)));

        // Reserved extension type 0x0000 fails closed
        let mut bad_ext = frame;
        bad_ext.extensions = vec![(0x0000, vec![1, 2])];
        prop_assert_eq!(bad_ext.encode(), Err(FrameError::ReservedExtension));
    }

    #[test]
    fn thin_codec_roundtrip_qos_and_strip_bounds(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        room_id in "[a-z0-9_-]{1,24}",
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        width in 1u16..16,
        height in 1u16..16,
    ) {
        let jh = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch,
            head_seq,
            sync_state: SyncState::Live.wire(),
        };

        // Thin profile forbids BulkBackfill QoS
        prop_assert!(matches!(
            encode_thin_frame(sender, stream_id, sequence, timestamp_ms, QosTier::BulkBackfill, SyncState::Live, &jh),
            Err(ThinCodecError::Invalid(_))
        ));

        let wire = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::StateReliable,
            SyncState::Live,
            &jh,
        ).unwrap();
        let (frame, meta, decoded) = decode_thin_frame(&wire).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(meta.qos, QosTier::StateReliable);
        prop_assert_eq!(decoded, jh);

        // DisplayStrip roundtrip within THIN_MAX_DISPLAY_STRIP_BYTES
        let byte_len = usize::from(width) * usize::from(height) * 2;
        prop_assume!(byte_len <= THIN_MAX_DISPLAY_STRIP_BYTES);
        let strip = ThinMessage::DisplayStrip {
            room_id: room_id.clone(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width,
            height,
            rgb565_bytes: vec![0x55; byte_len],
        };
        let strip_wire = encode_thin_frame(
            sender,
            stream_id,
            sequence + 1,
            timestamp_ms,
            QosTier::PresenceBestEffort,
            SyncState::Live,
            &strip,
        ).unwrap();
        let (_, _, decoded_strip) = decode_thin_frame(&strip_wire).unwrap();
        prop_assert_eq!(decoded_strip, strip);

        // Oversized DisplayStrip fails validation
        let oversized = ThinMessage::DisplayStrip {
            room_id,
            frame_id: 2,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 32,
            height: 16,
            rgb565_bytes: vec![0u8; 32 * 16 * 2],
        };
        prop_assert!(oversized.validate().is_err());
    }
}
