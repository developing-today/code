//! Run 51 property tests for `profile_negotiation` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::profile_negotiation::{
    CAP_KNOWN_MASK, EXT_CHUNK_META, EXT_INTEREST_SCOPE, EXT_QOS_TIER, EXT_SYNC_STATE,
    EXT_WIRE_PROFILE, FrameMetadata, InterestScope, NegotiationConfig, NegotiationError,
    ProfileSession, QosTier, SessionRole, SessionState, SyncState, WireProfile,
};
use proptest::prelude::*;

fn arb_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn arb_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
        Just(QosTier::BulkBackfill),
    ]
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_non_empty_profile_subset() -> impl Strategy<Value = Vec<WireProfile>> {
    (1u8..=15u8).prop_map(|mask| {
        let all = [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ];
        all.into_iter()
            .enumerate()
            .filter(|(idx, _)| (mask & (1u8 << idx)) != 0)
            .map(|(_, p)| p)
            .collect()
    })
}

proptest! {
    #[test]
    fn wire_enums_roundtrip_and_limits_monotonic(raw in any::<u8>()) {
        match WireProfile::from_wire(raw) {
            Some(profile) => {
                prop_assert!(raw <= 3);
                prop_assert_eq!(profile.wire(), raw);
                prop_assert_eq!(profile.capabilities_mask() & !CAP_KNOWN_MASK, 0);
            }
            None => prop_assert!(raw > 3),
        }

        match QosTier::from_wire(raw) {
            Some(qos) => {
                prop_assert!(raw <= 3);
                prop_assert_eq!(qos.wire(), raw);
                prop_assert_eq!(qos.priority_rank(), raw);
            }
            None => prop_assert!(raw > 3),
        }

        match SyncState::from_wire(raw) {
            Some(state) => {
                prop_assert!(raw <= 2);
                prop_assert_eq!(state.wire(), raw);
                prop_assert!(matches!(state.badge_suffix(), "" | "~" | "*"));
            }
            None => prop_assert!(raw > 2),
        }

        let ladder = [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ];
        for pair in ladder.windows(2) {
            let lo = pair[0];
            let hi = pair[1];
            prop_assert!(lo < hi);
            prop_assert!(lo.limits().max_frame_bytes <= hi.limits().max_frame_bytes);
            prop_assert!(lo.limits().max_rooms <= hi.limits().max_rooms);
            prop_assert!(lo.limits().max_extensions <= hi.limits().max_extensions);
            prop_assert!(lo.limits().max_tlv_bytes <= hi.limits().max_tlv_bytes);
            prop_assert_eq!(lo.capabilities_mask() & hi.capabilities_mask(), lo.capabilities_mask());
        }
    }

    #[test]
    fn interest_scope_canonical_roundtrip_and_profile_bounds(
        rooms in prop::collection::btree_set("[a-z0-9_-]{1,16}", 1..=6),
        profile in arb_profile(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let room_vec: Vec<String> = rooms.into_iter().collect();
        let single = InterestScope::SingleRoom(room_vec[0].clone());
        prop_assert!(single.validate_for_profile(profile).is_ok());

        let single_bytes = single.encode_canonical().expect("encode SingleRoom");
        prop_assert_eq!(InterestScope::decode_canonical(&single_bytes), Ok(single));

        let mut with_trailing = single_bytes.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(
            InterestScope::decode_canonical(&with_trailing),
            Err(NegotiationError::TrailingBytes(trailing.len()))
        );

        let multi = InterestScope::Rooms(room_vec.clone());
        let multi_bytes = multi.encode_canonical().expect("encode Rooms");
        prop_assert_eq!(InterestScope::decode_canonical(&multi_bytes), Ok(multi.clone()));

        if profile == WireProfile::Thin {
            prop_assert!(multi.validate_for_profile(profile).is_err());
            prop_assert!(InterestScope::Global.validate_for_profile(profile).is_err());
        } else {
            prop_assert!(multi.validate_for_profile(profile).is_ok());
            prop_assert!(InterestScope::Global.validate_for_profile(profile).is_ok());
        }

        // Duplicate room id is always rejected.
        let mut dup = room_vec;
        dup.push(dup[0].clone());
        prop_assert!(InterestScope::Rooms(dup).validate_for_profile(WireProfile::Server).is_err());
    }

    #[test]
    fn handshake_selects_highest_common_profile_and_echoes_nonce(
        client_offered in arb_non_empty_profile_subset(),
        server_offered in arb_non_empty_profile_subset(),
        client_caps in any::<u32>(),
        server_caps in any::<u32>(),
        nonce in any::<[u8; 16]>(),
        sender_c in any::<[u8; 32]>(),
        sender_s in any::<[u8; 32]>(),
        ts in any::<u64>(),
    ) {
        let client_min = *client_offered.iter().min().expect("non-empty");
        let server_min = *server_offered.iter().min().expect("non-empty");

        let client_cfg = NegotiationConfig {
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: client_offered.clone(),
            required_min_profile: client_min,
            capabilities: client_caps,
            max_frame_bytes: 262_144,
            min_frame_bytes: 256,
        };
        let server_cfg = NegotiationConfig {
            schema_minor: 0,
            min_schema_minor: 0,
            offered_profiles: server_offered.clone(),
            required_min_profile: server_min,
            capabilities: server_caps,
            max_frame_bytes: 262_144,
            min_frame_bytes: 256,
        };

        let mut initiator = ProfileSession::new(SessionRole::Initiator, client_cfg, false)
            .expect("valid client config");
        let mut responder = ProfileSession::new(SessionRole::Responder, server_cfg, false)
            .expect("valid server config");

        let hello = initiator
            .start_hello(sender_c, Some(sender_s), ts, nonce)
            .expect("start_hello succeeds");

        let expected_common = client_offered
            .iter()
            .copied()
            .filter(|p| server_offered.contains(p) && *p >= client_min && *p >= server_min)
            .max();

        let resp = responder.accept_hello_frame(&hello, sender_s, Some(sender_c), ts);
        match expected_common {
            Some(expected_profile) => {
                let (server_session, accept_frame) = resp.expect("common profile negotiates");
                let client_session = initiator
                    .handle_response_frame(&accept_frame)
                    .expect("client accepts valid server response");

                prop_assert_eq!(server_session.profile(), expected_profile);
                prop_assert_eq!(client_session.profile(), expected_profile);
                prop_assert_eq!(server_session.nonce(), nonce);
                prop_assert_eq!(client_session.nonce(), nonce);
                prop_assert_eq!(server_session.capabilities(), client_session.capabilities());
                prop_assert_eq!(
                    server_session.capabilities() & !expected_profile.capabilities_mask(),
                    0
                );
                prop_assert!(server_session.max_frame_bytes() <= expected_profile.limits().max_frame_bytes);
                prop_assert!(matches!(initiator.state(), SessionState::Active(_)));
                prop_assert!(matches!(responder.state(), SessionState::Active(_)));
            }
            None => {
                prop_assert!(resp.is_err());
                prop_assert!(matches!(responder.state(), SessionState::Rejected(_)));
            }
        }
    }

    #[test]
    fn frame_metadata_apply_preserves_other_tlvs_and_replaces_profile_tlvs(
        profile in arb_profile(),
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        room in "[a-z0-9_-]{1,12}",
        include_interest in any::<bool>(),
        chunk_payload in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let meta = FrameMetadata {
            profile,
            qos,
            sync_state,
            interest: include_interest.then(|| InterestScope::SingleRoom(room)),
        };
        let mut exts = vec![
            (EXT_CHUNK_META, chunk_payload.clone()),
            (EXT_WIRE_PROFILE, vec![255]),
            (EXT_QOS_TIER, vec![255]),
            (EXT_SYNC_STATE, vec![255]),
            (EXT_INTEREST_SCOPE, vec![0xde, 0xad]),
        ];

        meta.apply_to_extensions(&mut exts).expect("valid metadata applies");
        // Apply twice to confirm idempotency (no duplicate metadata keys).
        meta.apply_to_extensions(&mut exts).expect("idempotent re-apply");

        let preserved: Vec<&Vec<u8>> = exts
            .iter()
            .filter(|(k, _)| *k == EXT_CHUNK_META)
            .map(|(_, v)| v)
            .collect();
        prop_assert_eq!(preserved, vec![&chunk_payload]);

        let expected_len = if include_interest { 5 } else { 4 };
        prop_assert_eq!(exts.len(), expected_len);
    }
}
