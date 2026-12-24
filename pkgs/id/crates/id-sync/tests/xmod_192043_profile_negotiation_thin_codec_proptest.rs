//! Property-based invariants for [`id_sync::profile_negotiation`] and
//! [`id_sync::thin_codec`] (`#27689`, `#5808`, `#4406`, `#20785`).
//!
//! Covers:
//! - `WireProfile`, `QosTier`, and `SyncState` wire discriminant round-trips and
//!   unknown-byte fail-closed decoding.
//! - `InterestScope` canonical postcard round-trips and `WireProfile::Thin`
//!   single-room enforcement.
//! - `ProfileSession` initiator/responder handshake agreement, nonce-mismatch
//!   rejection, and duplicate-negotiation refusal.
//! - `thin_codec::encode_thin_frame` / `decode_thin_frame` round-trips across
//!   `ThinMessage` variants, `THIN_MAX_FRAME_BYTES` ceiling, `BulkBackfill`
//!   rejection, and oversized `DisplayStrip` refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, NegotiationError, NegotiationMessage, ProfileSession,
    QosTier, SessionRole, SessionState, SyncState, WireProfile, validate_room_id,
};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn arb_wire_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn arb_non_bulk_qos() -> impl Strategy<Value = QosTier> {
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

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,23}".prop_map(String::from)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_enums_round_trip_and_unknown_discriminants_rejected(raw in any::<u8>()) {
        for profile in [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ] {
            prop_assert_eq!(WireProfile::from_wire(profile.wire()), Some(profile));
        }
        if raw >= 4 {
            prop_assert_eq!(WireProfile::from_wire(raw), None);
        }

        for qos in [
            QosTier::ControlCritical,
            QosTier::StateReliable,
            QosTier::PresenceBestEffort,
            QosTier::BulkBackfill,
        ] {
            prop_assert_eq!(QosTier::from_wire(qos.wire()), Some(qos));
        }
        if raw >= 4 {
            prop_assert_eq!(QosTier::from_wire(raw), None);
        }

        for state in [SyncState::Live, SyncState::Stale, SyncState::OfflineAuthored] {
            prop_assert_eq!(SyncState::from_wire(state.wire()), Some(state));
        }
        prop_assert_eq!(SyncState::OfflineAuthored.badge_suffix(), "*");
        if raw >= 3 {
            prop_assert_eq!(SyncState::from_wire(raw), None);
        }
    }

    #[test]
    fn interest_scope_canonical_round_trip_and_thin_profile_guards(
        room_a in arb_room_id(),
        room_b in arb_room_id(),
    ) {
        prop_assert!(validate_room_id(&room_a).is_ok());
        prop_assert!(validate_room_id("").is_err());

        let single = InterestScope::SingleRoom(room_a.clone());
        prop_assert!(single.validate_for_profile(WireProfile::Thin).is_ok());
        let encoded = single.encode_canonical().expect("single room encodes");
        let decoded = InterestScope::decode_canonical(&encoded).expect("single room decodes");
        prop_assert_eq!(decoded, single);

        // Global scope is forbidden on Thin, permitted on Standard and above.
        prop_assert!(matches!(
            InterestScope::Global.validate_for_profile(WireProfile::Thin),
            Err(NegotiationError::InterestViolation(_))
        ));
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Standard).is_ok());

        // Multi-room list is forbidden on Thin.
        if room_a != room_b {
            let multi = InterestScope::Rooms(vec![room_a, room_b]);
            prop_assert!(matches!(
                multi.validate_for_profile(WireProfile::Thin),
                Err(NegotiationError::InterestViolation(_))
            ));
            let multi_enc = multi.encode_canonical().expect("multi room encodes");
            let multi_dec = InterestScope::decode_canonical(&multi_enc).expect("multi room decodes");
            prop_assert_eq!(multi_dec, multi);
        }
    }

    #[test]
    fn profile_session_handshake_agreement_and_nonce_mismatch_guard(
        profile in arb_wire_profile(),
        client_id in any::<[u8; 32]>(),
        server_id in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        nonce_flip_idx in 0usize..16usize,
        nonce_flip_mask in 1u8..=255u8,
        timestamp_ms in 1_000u64..=10_000_000u64,
    ) {
        let client_cfg = NegotiationConfig::for_profile(profile);
        let server_cfg = NegotiationConfig::server_all_profiles();

        let mut initiator = ProfileSession::new(SessionRole::Initiator, client_cfg.clone(), false)
            .expect("valid initiator config");
        let mut responder = ProfileSession::new(SessionRole::Responder, server_cfg.clone(), false)
            .expect("valid responder config");

        let hello_frame = initiator
            .start_hello(client_id, Some(server_id), timestamp_ms, nonce)
            .expect("hello frame builds");

        let (server_session, accept_frame) = responder
            .accept_hello_frame(&hello_frame, server_id, Some(client_id), timestamp_ms + 1)
            .expect("responder accepts valid hello");

        // Replaying hello on an already active responder fails closed.
        prop_assert_eq!(
            responder.accept_hello_frame(&hello_frame, server_id, Some(client_id), timestamp_ms + 2),
            Err(NegotiationError::DuplicateNegotiation)
        );

        let client_session = initiator
            .handle_response_frame(&accept_frame)
            .expect("initiator accepts valid response");

        prop_assert!(matches!(initiator.state(), SessionState::Active(_)));
        prop_assert!(matches!(responder.state(), SessionState::Active(_)));
        prop_assert_eq!(client_session.profile(), profile);
        prop_assert_eq!(client_session.profile(), server_session.profile());
        prop_assert_eq!(client_session.schema_minor(), server_session.schema_minor());
        prop_assert_eq!(client_session.capabilities(), server_session.capabilities());
        prop_assert_eq!(client_session.max_frame_bytes(), server_session.max_frame_bytes());
        prop_assert_eq!(client_session.nonce(), nonce);

        // Tampering with the echoed nonce in Accept must fail closed on a fresh initiator.
        let mut initiator_bad = ProfileSession::new(SessionRole::Initiator, client_cfg, false)
            .expect("valid initiator config");
        let _ = initiator_bad
            .start_hello(client_id, Some(server_id), timestamp_ms, nonce)
            .expect("hello frame builds");

        let parsed = NegotiationMessage::from_frame(&accept_frame).expect("accept parses");
        if let NegotiationMessage::Accept(mut accept) = parsed {
            accept.nonce[nonce_flip_idx] ^= nonce_flip_mask;
            let tampered_frame = NegotiationMessage::Accept(accept)
                .to_frame(
                    server_session.schema_minor(),
                    server_id,
                    Some(client_id),
                    timestamp_ms + 1,
                )
                .expect("tampered accept encodes");
            prop_assert_eq!(
                initiator_bad.handle_response_frame(&tampered_frame),
                Err(NegotiationError::NonceMismatch)
            );
        }
    }

    #[test]
    fn thin_codec_frame_round_trip_and_fail_closed_guards(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        room_id in arb_room_id(),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        qos in arb_non_bulk_qos(),
        sync_state in arb_sync_state(),
        resume_token in prop::collection::vec(any::<u8>(), 0..=32),
        strip_w in 1u16..=16u16,
        strip_h in 1u16..=16u16,
    ) {
        let messages = [
            ThinMessage::SubscribeRoom {
                room_id: room_id.clone(),
                resume_token: Some(resume_token),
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
                form_id: "form-1".to_owned(),
                action_id: "confirm".to_owned(),
            },
            ThinMessage::DisplayStrip {
                room_id: room_id.clone(),
                frame_id: 1,
                strip_index: 0,
                strip_count: 1,
                y_offset: 0,
                width: strip_w,
                height: strip_h,
                rgb565_bytes: vec![0xA5; usize::from(strip_w) * usize::from(strip_h) * 2],
            },
        ];

        for msg in &messages {
            prop_assert_eq!(msg.room_id(), room_id.as_str());
            prop_assert!(msg.validate().is_ok());

            let encoded = encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                qos,
                sync_state,
                msg,
            )
            .expect("valid thin message encodes");
            prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

            let (frame, meta, decoded) =
                decode_thin_frame(&encoded).expect("valid thin frame decodes");
            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(meta.profile, WireProfile::Thin);
            prop_assert_eq!(meta.qos, qos);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(&decoded, msg);
        }

        // BulkBackfill QoS is always forbidden on Thin.
        let bulk_res = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &messages[0],
        );
        prop_assert!(matches!(bulk_res, Err(ThinCodecError::Invalid(_))));

        // Oversized DisplayStrip fails closed.
        let oversized_strip = ThinMessage::DisplayStrip {
            room_id,
            frame_id: 2,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 32,
            height: 16,
            rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
        };
        prop_assert!(oversized_strip.validate().is_err());
    }
}
