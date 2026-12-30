//! Cross-module property-based tests for `profile_negotiation`, `rich_profile`,
//! and `thin_codec` wire invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    InterestScope, NegotiatedSession, NegotiationConfig, NegotiationError, ProfileSession, QosTier,
    SessionRole, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    InterpolationCadence, RichMessage, RichProfileError, RichReplicaEnvelope, decode_rich_frame,
    encode_rich_frame,
};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinMessage, decode_thin_frame, encode_thin_frame,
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

/// The thin profile forbids BulkBackfill QoS (production encode rejects it),
/// so thin-frame strategies draw only the three admissible tiers.
fn arb_qos_thin() -> impl Strategy<Value = QosTier> {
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

fn negotiate_pair(
    profile: WireProfile,
    client_id: [u8; 32],
    server_id: [u8; 32],
    nonce: [u8; 16],
) -> (ProfileSession, ProfileSession, NegotiatedSession) {
    let mut client = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(profile),
        false,
    )
    .unwrap();
    let mut server = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();

    let hello = client
        .start_hello(client_id, Some(server_id), 100, nonce)
        .unwrap();
    let (srv_active, accept) = server
        .accept_hello_bytes(&hello.encode().unwrap(), server_id, Some(client_id), 101)
        .unwrap();
    let cli_active = client
        .handle_response_bytes(&accept.encode().unwrap())
        .unwrap();
    assert_eq!(cli_active, srv_active);
    (client, server, cli_active)
}

proptest! {
    #[test]
    fn profile_negotiation_converges_and_rejects_replay(
        profile in arb_profile(),
        client_id in any::<[u8; 32]>(),
        server_id in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
    ) {
        let (mut client, mut server, active) = negotiate_pair(profile, client_id, server_id, nonce);
        prop_assert_eq!(active.profile(), profile);
        prop_assert_eq!(active.nonce(), nonce);

        // A second start_hello on an already-active initiator must fail closed.
        prop_assert_eq!(
            client.start_hello(client_id, Some(server_id), 102, nonce),
            Err(NegotiationError::DuplicateNegotiation)
        );
        // Replaying a fresh hello to an already-active responder must fail closed.
        let mut fresh = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(profile),
            false,
        )
        .unwrap();
        let replay = fresh.start_hello(client_id, Some(server_id), 103, nonce).unwrap();
        prop_assert_eq!(
            server.accept_hello_bytes(&replay.encode().unwrap(), server_id, Some(client_id), 104),
            Err(NegotiationError::DuplicateNegotiation)
        );
    }

    #[test]
    fn rich_frame_enforces_profile_gate_and_round_trips(
        profile in arb_profile(),
        room in "[a-z0-9_-]{1,24}",
        epoch in 0u64..10_000,
        base_seq in 0u64..10_000,
        head_seq in 0u64..10_000,
        is_full in any::<bool>(),
        target_hz in 30u16..=60,
        tick_rate_hz in 1u16..=120,
        qos in arb_qos(),
        sync_state in arb_sync_state(),
        payload in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let (_, _, session) = negotiate_pair(profile, [1; 32], [2; 32], [3; 16]);
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };
        // Production RichReplicaEnvelope::new rejects head_seq < base_seq
        // (InvalidReplica); generate the head as base + a non-negative delta.
        let env = RichReplicaEnvelope::new(
            room.clone(),
            epoch,
            base_seq,
            base_seq + head_seq,
            is_full,
            sync_state,
            cadence,
            1,
            payload,
        )
        .unwrap();
        let msg = RichMessage::Replica(env);

        let res = encode_rich_frame(
            &session,
            [1; 32],
            None,
            1,
            1,
            1_000,
            qos,
            sync_state,
            Some(InterestScope::SingleRoom(room)),
            &msg,
        );

        match profile {
            WireProfile::Thin | WireProfile::Standard => {
                prop_assert!(matches!(res, Err(RichProfileError::ProfileDisallowed(p)) if p == profile));
            }
            WireProfile::Rich | WireProfile::Server => {
                let wire = res.unwrap();
                let (_, _, decoded) = decode_rich_frame(&session, &wire).unwrap();
                prop_assert_eq!(decoded, msg);
            }
        }
    }

    #[test]
    fn rich_replica_envelope_rejects_digest_tampering(
        room in "[a-z0-9_-]{1,16}",
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        byte_idx in 0usize..32,
        mask in 1u8..=255,
    ) {
        let cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 20,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };
        let mut env = RichReplicaEnvelope::new(
            room,
            1,
            0,
            1,
            true,
            SyncState::Live,
            cadence,
            7,
            payload,
        )
        .unwrap();
        env.payload_blake3[byte_idx] ^= mask;
        prop_assert!(env.validate().is_err());
    }

    #[test]
    fn thin_frame_round_trips_within_mtu_and_rejects_oversized_wire(
        room in "[a-z0-9_-]{1,24}",
        token in proptest::option::of(proptest::collection::vec(any::<u8>(), 0..=32)),
        qos in arb_qos_thin(),
        sync_state in arb_sync_state(),
        extra in 1usize..=64,
    ) {
        let msg = ThinMessage::SubscribeRoom {
            room_id: room,
            resume_token: token,
        };
        let wire = encode_thin_frame(
            [0x11; 32],
            1,
            1,
            1_700_000_000_000,
            qos,
            sync_state,
            &msg,
        )
        .unwrap();
        prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);
        let (_, _, decoded) = decode_thin_frame(&wire).unwrap();
        prop_assert_eq!(decoded, msg);

        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + extra];
        prop_assert!(decode_thin_frame(&oversized).is_err());
    }
}
