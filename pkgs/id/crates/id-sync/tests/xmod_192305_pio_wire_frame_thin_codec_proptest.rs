//! Cross-module property-based tests for `pio`, `wire_frame`, and `thin_codec`.
//!
//! Producer batch `20261223-192305` (Rank #1, seed `661b42de80b378cc`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn arb_frame_kind() -> impl Strategy<Value = FrameKind> {
    prop_oneof![
        Just(FrameKind::CapabilityNegotiation),
        Just(FrameKind::Handshake),
        Just(FrameKind::Direct),
        Just(FrameKind::Relayed),
        Just(FrameKind::Control),
        Just(FrameKind::Error),
        Just(FrameKind::Diagnostic),
    ]
}

fn arb_carrier_class() -> impl Strategy<Value = CarrierClass> {
    prop_oneof![
        Just(CarrierClass::Stream),
        Just(CarrierClass::Message),
        Just(CarrierClass::Text),
        Just(CarrierClass::IdBundle),
    ]
}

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
    #[test]
    fn pio_bind_hash_epoch_overlap_and_rbsr_reconcile_exact_symmetric_diff(
        ns in "[a-z0-9_-]{1,16}",
        topic in "[a-z0-9_-]{1,16}",
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
        epoch in 1u64..10_000,
        local_entries in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        remote_entries in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        leaf_size in 1u64..8,
    ) {
        let interest = Interest {
            namespace: ns,
            topic,
        };
        let cap_hash_a = read_cap_hash(&cap_a);
        let cap_hash_b = read_cap_hash(&cap_b);
        let bh_a = bind_hash(&interest, &cap_hash_a);
        prop_assert_eq!(bh_a, bind_hash(&interest, &cap_hash_a));

        let matching_ann = PioAnnouncement::new(&interest, &cap_hash_a, epoch);
        let wrong_epoch_ann = PioAnnouncement::new(&interest, &cap_hash_a, epoch + 1);
        let other_cap_ann = PioAnnouncement::new(&interest, &cap_hash_b, epoch);

        let shared = overlap(
            &[(interest.clone(), cap_hash_a)],
            &[matching_ann, wrong_epoch_ann, other_cap_ann],
            epoch,
        );
        prop_assert_eq!(shared, vec![bh_a]);

        let none_in_other_epoch = overlap(
            &[(interest, cap_hash_a)],
            &[matching_ann],
            epoch.wrapping_add(2),
        );
        prop_assert!(none_in_other_epoch.is_empty());

        let rec = reconcile(&local_entries, &remote_entries, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> =
            local_entries.difference(&remote_entries).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> =
            remote_entries.difference(&local_entries).copied().collect();
        prop_assert_eq!(rec.only_local, expected_local);
        prop_assert_eq!(rec.only_remote, expected_remote);
        prop_assert!(rec.rounds >= 1);
    }

    #[test]
    fn wire_frame_encode_decode_and_carrier_roundtrip(
        kind in arb_frame_kind(),
        minor in 0u16..16,
        flags in 0u8..8,
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_tag in 1u16..512,
        ext_val in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        class in arb_carrier_class(),
    ) {
        prop_assert_eq!(FrameKind::from_wire(kind.wire()), Some(kind));
        prop_assert_eq!(carrier::class_of("quic"), Some(CarrierClass::Stream));
        prop_assert_eq!(carrier::class_of("wss"), Some(CarrierClass::Message));
        prop_assert_eq!(carrier::class_of("rest"), Some(CarrierClass::Text));
        prop_assert_eq!(carrier::class_of("idbundle"), Some(CarrierClass::IdBundle));
        prop_assert!(carrier::security_tier_of("quic").is_some());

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
            extensions: vec![(ext_tag, ext_val.clone())],
            payload,
        };

        let encoded = frame.encode().expect("valid FrameV1 encodes");
        let decoded = FrameV1::decode(&encoded).expect("canonical FrameV1 decodes");
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.endpoint_kind(), Ok(kind));
        prop_assert_eq!(decoded.extension(ext_tag), Ok(Some(ext_val.as_slice())));

        let wrapped = carrier::wrap(class, &encoded).expect("carrier wraps frame");
        let unwrapped = carrier::unwrap(class, &wrapped).expect("carrier unwraps frame");
        prop_assert_eq!(unwrapped, encoded);

        let mut bad_ext = frame;
        bad_ext.extensions.push((0, vec![1]));
        prop_assert_eq!(bad_ext.encode(), Err(FrameError::ReservedExtension));
    }

    #[test]
    fn thin_codec_roundtrip_carrier_wrap_and_oversized_rejection(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in "[a-z0-9_-]{1,24}",
        class in arb_carrier_class(),
        extra_bytes in 1usize..64,
    ) {
        let msg = ThinMessage::UnsubscribeRoom {
            room_id: room_id.clone(),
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
        .expect("thin frame encodes");
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let wrapped = carrier::wrap(class, &encoded).expect("carrier wraps thin frame");
        let unwrapped = carrier::unwrap(class, &wrapped).expect("carrier unwraps thin frame");
        let (frame, meta, decoded_msg) =
            decode_thin_frame(&unwrapped).expect("thin frame decodes");

        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded_msg, msg);

        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &ThinMessage::UnsubscribeRoom { room_id },
        );
        prop_assert!(matches!(bulk_err, Err(ThinCodecError::Invalid(_))));

        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + extra_bytes];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(oversized.len()))
        );
    }

    #[test]
    fn pio_overlap_feeds_thin_frame_room_id_and_frame_v1_extension(
        ns in "[a-z0-9]{1,8}",
        topic in "[a-z0-9]{1,8}",
        cap in prop::collection::vec(any::<u8>(), 4..24),
        epoch in 1u64..1000,
        sender in any::<[u8; 32]>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
    ) {
        let interest = Interest {
            namespace: ns,
            topic,
        };
        let cap_hash = read_cap_hash(&cap);
        let ann = PioAnnouncement::new(&interest, &cap_hash, epoch);
        let shared = overlap(&[(interest, cap_hash)], &[ann], epoch);
        prop_assert_eq!(shared.len(), 1);

        let bh = shared[0].0;
        let room_id = format!(
            "r-{:02x}{:02x}{:02x}{:02x}",
            bh[0], bh[1], bh[2], bh[3]
        );
        let msg = ThinMessage::UnsubscribeRoom {
            room_id: room_id.clone(),
        };
        let bytes = encode_thin_frame(sender, 7, 1, 1_700_000_000, qos, sync_state, &msg)
            .expect("thin frame from pio bind hash encodes");
        let text_unit = carrier::wrap(CarrierClass::Text, &bytes).expect("text carrier wraps");
        let raw = carrier::unwrap(CarrierClass::Text, &text_unit).expect("text carrier unwraps");
        let (frame, _meta, decoded) = decode_thin_frame(&raw).expect("decodes after text carrier");

        prop_assert_eq!(frame.major, SCHEMA_MAJOR);
        prop_assert_eq!(decoded, ThinMessage::UnsubscribeRoom { room_id });
    }
}
