#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering `rich_profile`, `host`,
//! and `federation::record_join` (Run 20261224-071518).

use std::sync::{Arc, Mutex};

use anyhow::Error;
use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::artifact::{SignedArtifact, Stored};
use id_sync::envelope::Envelope as FriendEnvelope;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::host::{Availability, EnvelopeReceived, SessionHost};
use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, ProfileSession, QosTier, SessionRole, SessionState,
    SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
    RichMessage, RichProfileError, RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
};
use proptest::prelude::*;

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,23}".prop_map(String::from)
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn negotiate_pair(
    client_profile: WireProfile,
    nonce: [u8; 16],
    ts_ms: u64,
) -> (NegotiatedSession, NegotiatedSession) {
    let mut client = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(client_profile),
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
        .start_hello([0x11; 32], Some([0x22; 32]), ts_ms, nonce)
        .unwrap()
        .encode()
        .unwrap();
    let (server_session, accept) = server
        .accept_hello_bytes(
            &hello,
            [0x22; 32],
            Some([0x11; 32]),
            ts_ms.saturating_add(1),
        )
        .unwrap();
    let client_session = client
        .handle_response_bytes(&accept.encode().unwrap())
        .unwrap();
    assert!(matches!(client.state(), SessionState::Active(_)));
    assert!(matches!(server.state(), SessionState::Active(_)));
    (client_session, server_session)
}

#[derive(Clone, Debug)]
struct MockHost {
    busy: bool,
    seen_envelopes: Arc<Mutex<usize>>,
}

impl SessionHost for MockHost {
    async fn receive_envelope(
        &self,
        _envelope: FriendEnvelope,
    ) -> Result<Availability<Option<EnvelopeReceived>>, Error> {
        if self.busy {
            return Ok(Availability::Busy);
        }
        let mut count = self.seen_envelopes.lock().unwrap();
        let outcome = if *count == 0 {
            EnvelopeReceived::Applied
        } else {
            EnvelopeReceived::Duplicate
        };
        *count += 1;
        Ok(Availability::Available(Some(outcome)))
    }

    async fn receive_artifact(
        &self,
        _artifact: SignedArtifact,
    ) -> Result<Availability<Option<Stored>>, Error> {
        if self.busy {
            return Ok(Availability::Busy);
        }
        Ok(Availability::Available(None))
    }

    async fn read_artifacts(
        &self,
        _account: String,
        _after: u64,
    ) -> Result<Availability<Vec<SignedArtifact>>, Error> {
        if self.busy {
            return Ok(Availability::Busy);
        }
        Ok(Availability::Available(Vec::new()))
    }
}

proptest! {
    #[test]
    fn rich_profile_replica_frame_roundtrips_and_rejects_non_rich_profiles(
        room_id in arb_room_id(),
        epoch in 0u64..1000,
        base_seq in 0u64..1000,
        delta_seq in 0u64..500,
        is_snapshot in any::<bool>(),
        sync_state in arb_sync_state(),
        qos in arb_qos(),
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1u16..240,
        max_extrapolation_ms in 0u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1u8..=MAX_JITTER_BUFFER_FRAMES,
        entity_count in 0u32..500,
        payload in prop::collection::vec(any::<u8>(), 0..256),
        nonce in any::<[u8; 16]>(),
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert_eq!(cadence.validate(), Ok(()));
        let interval = cadence.frame_interval_ms();
        prop_assert!(interval > 0.0 && interval.is_finite());

        let env = RichReplicaEnvelope::new(
            room_id,
            epoch,
            base_seq,
            base_seq + delta_seq,
            is_snapshot,
            sync_state,
            cadence,
            entity_count,
            payload,
        )
        .unwrap();
        prop_assert_eq!(env.sync_state_enum(), Some(sync_state));
        let msg = RichMessage::Replica(env);

        let (rich_client, rich_server) = negotiate_pair(WireProfile::Rich, nonce, 10_000);
        let wire = encode_rich_frame(
            &rich_client,
            [0x11; 32],
            Some([0x22; 32]),
            1,
            1,
            10_010,
            qos,
            sync_state,
            None,
            &msg,
        )
        .unwrap();
        let (_frame, meta, decoded) = decode_rich_frame(&rich_server, &wire).unwrap();
        prop_assert_eq!(meta.profile, WireProfile::Rich);
        prop_assert_eq!(decoded, msg.clone());

        // Thin profile must be rejected with ProfileDisallowed.
        let (thin_client, _) = negotiate_pair(WireProfile::Thin, nonce, 10_000);
        let res = encode_rich_frame(
            &thin_client,
            [0x11; 32],
            Some([0x22; 32]),
            1,
            1,
            10_010,
            qos,
            sync_state,
            None,
            &msg,
        );
        prop_assert_eq!(res, Err(RichProfileError::ProfileDisallowed(WireProfile::Thin)));
    }

    #[test]
    fn rich_profile_prefetch_and_asset_validation_enforces_bounds(
        room_ids in prop::collection::btree_set(arb_room_id(), 0..=MAX_PREFETCH_ROOMS),
        asset_id in arb_room_id(),
        byte_len in 1u64..=MAX_ASSET_BYTES,
        immutable in any::<bool>(),
        digest in any::<[u8; 32]>(),
    ) {
        let hint = PrefetchHint {
            room_ids: room_ids.into_iter().collect(),
            cabinet_ids: Vec::new(),
            priority: 1,
        };
        prop_assert_eq!(hint.validate(), Ok(()));

        let asset = AssetDescriptor {
            asset_id,
            blake3_digest: digest,
            url: "https://cdn.example.com/assets/model.glb".to_owned(),
            byte_len,
            content_type: "model/gltf-binary".to_owned(),
            immutable,
        };
        prop_assert_eq!(asset.validate(), Ok(()));

        // Non-HTTPS URL must be rejected.
        let mut insecure = asset;
        insecure.url = "http://cdn.example.com/assets/model.glb".to_owned();
        prop_assert!(matches!(insecure.validate(), Err(RichProfileError::InvalidAsset(_))));
    }

    #[test]
    fn record_join_accepts_valid_signed_graph_record_and_rejects_mismatches(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        body_text in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let vk_a = key_a.verifying_key().to_bytes();
        let vk_b = key_b.verifying_key().to_bytes();

        let record = GraphRecord::new(
            LogicalGraphId::new(graph_id),
            vec![Triple::new(
                Term::typed(1, b"urn:note:1".to_vec()),
                Term::typed(2, b"body".to_vec()),
                Term::typed(3, body_text.into_bytes()),
            )],
        );
        let signed = record.sign("namespace/notes", "alice", &key_a).unwrap();
        let bytes = signed.envelope.canonical_bytes().unwrap();
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk_a, &graph_id, &bytes), Ok(()));

        // Wrong event_id -> EventIdMismatch.
        let mut bad_eid = event_id;
        bad_eid[0] ^= 0xFF;
        prop_assert!(is_joined_record(&bad_eid, &bytes));
        prop_assert_eq!(
            check_join(&bad_eid, &vk_a, &graph_id, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Wrong object_id -> ObjectMismatch.
        let mut bad_obj = graph_id;
        bad_obj[0] ^= 0xFF;
        prop_assert_eq!(
            check_join(&event_id, &vk_a, &bad_obj, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Wrong verifying_key -> SignerMismatch (when keys differ).
        if vk_b != vk_a {
            prop_assert_eq!(
                check_join(&event_id, &vk_b, &graph_id, &bytes),
                Err(JoinRefusal::SignerMismatch)
            );
        }
    }

    #[test]
    fn record_join_rejects_arbitrary_non_envelope_bytes_addressed_by_digest(
        raw in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let digest = *blake3::hash(&raw).as_bytes();
        prop_assert!(is_joined_record(&digest, &raw));
        // Random bytes should not decode as a valid signed record envelope.
        let res = check_join(&digest, &[0u8; 32], &[0u8; 32], &raw);
        prop_assert!(res.is_err());
    }
}

#[tokio::test]
async fn session_host_availability_and_busy_contract() {
    let busy_host = MockHost {
        busy: true,
        seen_envelopes: Arc::new(Mutex::new(0)),
    };
    let read = busy_host
        .read_artifacts("alice".to_owned(), 0)
        .await
        .unwrap();
    assert!(matches!(read, Availability::Busy));

    let ready_host = MockHost {
        busy: false,
        seen_envelopes: Arc::new(Mutex::new(0)),
    };
    let read_ok = ready_host
        .read_artifacts("alice".to_owned(), 0)
        .await
        .unwrap();
    assert!(matches!(read_ok, Availability::Available(ref v) if v.is_empty()));
}
