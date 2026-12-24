#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `id_sync::wire_frame`,
//! `id_sync::pio`, and `id_sync::thin_codec` (run 20261223-222003).
//!
//! Covers:
//! - `thin_codec` frame round-trip across all four `wire_frame::carrier::CarrierClass`
//!   transports (`Stream`, `Message`, `Text`, `IdBundle`).
//! - `pio` bind-hash determinism, symmetric overlap, and exact symmetric-difference
//!   reconciliation carried inside canonical `FrameV1` payloads.
//! - `wire_frame` stream truncation/trailing rejection, `FrameKind` wire bijection,
//!   and reserved extension `0x0000` fail-closed behavior.

use std::collections::BTreeSet;

use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn thin_frame_roundtrip_and_all_four_wire_frame_carriers(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in "[a-zA-Z0-9_-]{1,20}",
        resume_token in prop::option::of(prop::collection::vec(any::<u8>(), 0..=24)),
    ) {
        let msg = ThinMessage::SubscribeRoom {
            room_id,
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
        .unwrap();
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded).unwrap();
            let unwrapped = carrier::unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(&unwrapped, &encoded);

            let (frame, meta, decoded) = decode_thin_frame(&unwrapped).unwrap();
            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(frame.stream_id, stream_id);
            prop_assert_eq!(frame.sequence, sequence);
            prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
            prop_assert_eq!(meta.profile, WireProfile::Thin);
            prop_assert_eq!(meta.qos, qos);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(decoded, msg.clone());
        }
    }

    #[test]
    fn pio_overlap_and_reconcile_carried_inside_wire_frame_v1(
        ns in "[a-z0-9/_-]{1,12}",
        topic in "[a-z0-9/_-]{1,12}",
        cap in prop::collection::vec(any::<u8>(), 1..=24),
        epoch in any::<u64>(),
        local_set in prop::collection::btree_set(prop::array::uniform32(any::<u8>()), 0..=16),
        remote_set in prop::collection::btree_set(prop::array::uniform32(any::<u8>()), 0..=16),
        leaf_size in 0_usize..=8,
    ) {
        let interest = Interest {
            namespace: ns,
            topic,
        };
        let cap_hash = read_cap_hash(&cap);
        let bh = bind_hash(&interest, &cap_hash);
        prop_assert_eq!(bh, bind_hash(&interest, &cap_hash));

        let ann = [PioAnnouncement {
            bind_hash: bh,
            epoch,
        }];
        let matched = overlap(&[(interest, cap_hash)], &ann, epoch);
        prop_assert_eq!(matched.len(), 1);
        prop_assert_eq!(matched[0], bh);

        let diff = reconcile(&local_set, &remote_set, leaf_size.try_into().unwrap());
        let expected_local_only: BTreeSet<[u8; 32]> =
            local_set.difference(&remote_set).copied().collect();
        let expected_remote_only: BTreeSet<[u8; 32]> =
            remote_set.difference(&local_set).copied().collect();
        let got_local_only: BTreeSet<[u8; 32]> = diff.only_local.iter().copied().collect();
        let got_remote_only: BTreeSet<[u8; 32]> = diff.only_remote.iter().copied().collect();
        prop_assert_eq!(got_local_only, expected_local_only);
        prop_assert_eq!(got_remote_only, expected_remote_only);

        // Carry reconciled payload inside FrameV1 over Stream carrier.
        let mut payload = Vec::new();
        for digest in &diff.only_local {
            payload.extend_from_slice(digest);
        }
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Sync.wire(),
            flags: 0,
            sender: bh.0,
            recipient: None,
            stream_id: 1,
            sequence: epoch,
            timestamp_ms: 1_000,
            extensions: Vec::new(),
            payload,
        };
        let canonical = frame.encode().unwrap();
        let wrapped = carrier::wrap(CarrierClass::Stream, &canonical).unwrap();
        let unwrapped = carrier::unwrap(CarrierClass::Stream, &wrapped).unwrap();
        prop_assert_eq!(FrameV1::decode(&unwrapped).unwrap(), frame);
    }

    #[test]
    fn wire_frame_stream_truncation_trailing_and_reserved_extension_fail_closed(
        sender in any::<[u8; 32]>(),
        raw_kind in any::<u16>(),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
        extra in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let mut frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: raw_kind,
            flags: 0,
            sender,
            recipient: None,
            stream_id: 7,
            sequence: 1,
            timestamp_ms: 42,
            extensions: Vec::new(),
            payload,
        };
        match FrameKind::from_wire(raw_kind) {
            Some(k) => {
                prop_assert_eq!(k.wire(), raw_kind);
                prop_assert_eq!(frame.endpoint_kind(), Ok(k));
            }
            None => {
                let err = frame.endpoint_kind().unwrap_err();
                prop_assert_eq!(err.clone(), FrameError::UnknownKind(raw_kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }

        let canonical = frame.encode().unwrap();
        let wrapped = carrier::wrap(CarrierClass::Stream, &canonical).unwrap();
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &wrapped[..wrapped.len() - 1]),
            Err(FrameError::Truncated)
        );
        let mut padded = wrapped;
        padded.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &padded),
            Err(FrameError::Trailing(extra.len()))
        );

        frame.extensions.push((0x0000, vec![0xAA]));
        prop_assert_eq!(frame.encode(), Err(FrameError::ReservedExtension));
    }
}
