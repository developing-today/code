#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `thin_codec` and `relay_gate` (Run 47).
//!
//! Covers default-feature invariants:
//! - `thin_codec::encode_thin_frame` / `decode_thin_frame` canonical round-trips across
//!   `ThinMessage` variants and QoS/SyncState combinations
//! - `thin_codec` fail-closed rejection of `QosTier::BulkBackfill`, trailing bytes, and
//!   oversized frames (`> THIN_MAX_FRAME_BYTES`)
//! - `relay_gate::RelayGate` §4.2 decision ordering: unauthorized, forward, duplicate,
//!   already-in-chain, hop-cap refusal, and bounded dedupe cache eviction invariants

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn thin_codec_round_trips_all_core_variants_and_rejects_bulk_and_trailing(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in "[a-z0-9_-]{1,20}",
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        strip_w in 1u16..=8u16,
        strip_h in 1u16..=8u16,
        extra_tail in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let variants = [
            ThinMessage::SubscribeRoom {
                room_id: room_id.clone(),
                resume_token: None,
            },
            ThinMessage::UnsubscribeRoom {
                room_id: room_id.clone(),
            },
            ThinMessage::JournalHead {
                room_id: room_id.clone(),
                epoch,
                head_seq,
                sync_state: sync_state.wire(),
            },
            ThinMessage::ConfirmAct {
                room_id: room_id.clone(),
                correlation_seq: sequence,
                form_id: "f1".to_owned(),
                action_id: "ok".to_owned(),
            },
            ThinMessage::DisplayStrip {
                room_id: room_id.clone(),
                frame_id: 1,
                strip_index: 0,
                strip_count: 1,
                y_offset: 0,
                width: strip_w,
                height: strip_h,
                rgb565_bytes: vec![0x5A; usize::from(strip_w) * usize::from(strip_h) * 2],
            },
        ];

        for msg in &variants {
            let encoded = encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                qos,
                sync_state,
                msg,
            ).unwrap();
            prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

            let (frame, meta, decoded) = decode_thin_frame(&encoded).unwrap();
            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(frame.stream_id, stream_id);
            prop_assert_eq!(frame.sequence, sequence);
            prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
            prop_assert_eq!(meta.profile, WireProfile::Thin);
            prop_assert_eq!(meta.qos, qos);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(&decoded, msg);

            let mut with_tail = encoded.clone();
            with_tail.extend_from_slice(&extra_tail);
            prop_assert!(decode_thin_frame(&with_tail).is_err());
        }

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
    }

    #[test]
    fn thin_codec_rejects_oversized_raw_frame(extra in 1usize..=64usize) {
        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + extra];
        prop_assert!(matches!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(_))
        ));
    }

    #[test]
    fn relay_gate_enforces_auth_forward_dedupe_loop_and_hop_cap(
        origin_secret in any::<[u8; 32]>(),
        relay_secret in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,16}",
        seq in 1u64..=10_000u64,
        at in 1u64..=1_900_000_000u64,
        received_at in 1u64..=1_900_000_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_secret);
        let relay_key = SigningKey::from_bytes(&relay_secret);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "post",
            ChainedContent::Inline { bytes: payload },
            at,
        ).unwrap();
        let origin_id = env.origin.clone();
        let msg = RelayedMessage::new(env);

        // Unauthorized gate refuses without recording dedupe.
        let mut unauth_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        prop_assert_eq!(
            unauth_gate.decide(&msg, received_at),
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: origin_id.clone(),
                group: group.clone(),
            })
        );
        prop_assert_eq!(unauth_gate.forwarded(), 0);
        prop_assert_eq!(unauth_gate.dedupe_len(), 0);

        // Authorized gate forwards once, refuses redelivery as Duplicate,
        // and refuses an echo carrying its own hop as AlreadyInChain.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_id);
        let mut gate = RelayGate::new(&relay_key, frontier.clone());
        let forwarded = match gate.decide(&msg, received_at) {
            GateDecision::Forward(out) => out,
            GateDecision::Refuse(r) => {
                prop_assert!(false, "unexpected refusal: {r}");
                unreachable!("prop_assert! above returns on failure")
            }
        };
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(&forwarded.hops[0].relay, &gate.relay_id());
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        prop_assert_eq!(
            gate.decide(&msg, received_at + 1),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );
        prop_assert_eq!(
            gate.decide(&forwarded, received_at + 2),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );
        prop_assert_eq!(gate.forwarded(), 1);

        // Hop cap of 0 refuses with CapReached.
        let mut cap_gate = RelayGate::with_max_hops(&relay_key, frontier, 0);
        prop_assert_eq!(
            cap_gate.decide(&msg, received_at),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
        prop_assert_eq!(cap_gate.forwarded(), 0);
    }

    #[test]
    fn relay_gate_dedupe_capacity_bounds_retained_ids(
        origin_secret in any::<[u8; 32]>(),
        relay_secret in any::<[u8; 32]>(),
        cap in 1usize..=6usize,
        count in 1usize..=12usize,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_secret);
        let relay_key = SigningKey::from_bytes(&relay_secret);

        let sample_env = ChainedEnvelope::signed(
            &origin_key,
            "grp-cap",
            0,
            Vec::new(),
            "post",
            ChainedContent::Inline { bytes: vec![1] },
            100,
        ).unwrap();
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp-cap", &sample_env.origin);

        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier, cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);

        for i in 0..count {
            let env = ChainedEnvelope::signed(
                &origin_key,
                "grp-cap",
                (i as u64) + 1,
                Vec::new(),
                "post",
                ChainedContent::Inline { bytes: vec![(i & 0xFF) as u8] },
                100 + i as u64,
            ).unwrap();
            let msg = RelayedMessage::new(env);
            let decision = gate.decide(&msg, 200 + i as u64);
            prop_assert!(matches!(decision, GateDecision::Forward(_)));
            prop_assert!(gate.dedupe_len() <= cap);
        }

        let expected_evicted = count.saturating_sub(cap) as u64;
        prop_assert_eq!(gate.evicted_count(), expected_evicted);
        prop_assert_eq!(gate.dedupe_len(), count.min(cap));
    }
}
