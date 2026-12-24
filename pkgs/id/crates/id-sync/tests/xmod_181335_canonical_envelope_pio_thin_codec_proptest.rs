//! Cross-module property-based tests for `canonical_envelope`, `pio`, and
//! `thin_codec` (run 20261223-181335).
//!
//! Verifies `canonical_envelope` `ReplyRouteV1` round-trips, `CapabilityChainV1`
//! delegation & verification, `CanonicalEnvelopeV1` sign/encode/decode/verify,
//! and `Admission::admit` validity/revocation/nonce invariants; `pio` binding
//! hashes, `overlap` symmetry, and `reconcile` exact set-difference invariants;
//! and `thin_codec` frame encode/decode round-trips and fail-closed guards.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EnvelopeFieldsV1, PayloadV1, ReplyRouteV1,
};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{ThinCodecError, decode_thin_frame, encode_thin_frame};
use id_wire::ThinMessage;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_canonical_envelope_reply_route_delegation_and_admission(
        root_seed in any::<[u8; 32]>(),
        delegate_seed in any::<[u8; 32]>(),
        env_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        payload_bytes in prop::collection::vec(any::<u8>(), 0..128),
        nonce in 1_u64..10_000,
    ) {
        // 1. ReplyRouteV1 encode/decode/hash round-trip.
        let route = ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address: b"https://relay.example/hook".to_vec(),
            min_security_tier: 2,
            correlation: Some(vec![1, 2, 3]),
        };
        let route_bytes = route.encode().unwrap();
        let decoded_route = ReplyRouteV1::decode(&route_bytes).unwrap();
        prop_assert_eq!(decoded_route, route.clone());
        let route_hash = route.hash().unwrap();

        // 2. CapabilityChainV1 root -> delegate verification.
        let root_key = SigningKey::from_bytes(&root_seed);
        let delegate_key = SigningKey::from_bytes(&delegate_seed);
        let delegate_pk = delegate_key.verifying_key().to_bytes();

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            // Production chain scope must be sorted and unique
            // ("scope is not sorted and unique").
            root_scope: vec!["world.read".to_owned(), "world.write".to_owned()],
            root_expires_at_ms: 10_000,
            links: Vec::new(),
        };
        chain
            .delegate(&root_key, delegate_pk, vec!["world.write".to_owned()], 9_000)
            .unwrap();
        prop_assert_eq!(chain.holder(), delegate_pk);
        chain.verify().unwrap();

        // 3. Sign, encode, decode, verify CanonicalEnvelopeV1.
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id,
            issuer: delegate_pk,
            audience: AudienceV1::World(world_id),
            reply_route_hash: Some(route_hash),
            capability_proof: chain,
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 1_000,
            expires_at_ms: 8_000,
            replay_nonce: nonce,
            payload: PayloadV1::Inline(payload_bytes),
        };
        let env = fields.sign(&delegate_key).unwrap();
        env.verify().unwrap();
        let encoded = env.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.clone(), env);

        // 4. Admission enforces validity window, revocation, and duplicate/nonce tracking.
        let mut admission = Admission::new();
        prop_assert!(matches!(
            admission.admit(&decoded, 999, |_| false),
            Err(AdmissionError::NotYetValid(1_000))
        ));
        prop_assert!(matches!(
            admission.admit(&decoded, 8_001, |_| false),
            Err(AdmissionError::Expired(_))
        ));
        prop_assert!(matches!(
            admission.admit(&decoded, 2_000, |_| true),
            Err(AdmissionError::Revoked(_))
        ));
        prop_assert_eq!(
            admission.admit(&decoded, 2_000, |_| false).unwrap(),
            Admitted::Fresh
        );
        prop_assert_eq!(
            admission.admit(&decoded, 2_001, |_| false).unwrap(),
            Admitted::Duplicate
        );
    }

    #[test]
    fn prop_pio_binding_overlap_and_reconcile_exact_set_difference(
        cap_bytes in prop::collection::vec(any::<u8>(), 1..64),
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        epoch in 1_u64..1_000,
    ) {
        let cap_hash = read_cap_hash(&cap_bytes);
        let i1 = Interest {
            namespace: "worlds".to_owned(),
            topic: "harbor".to_owned(),
        };
        let i2 = Interest {
            namespace: "worlds".to_owned(),
            topic: "beacon".to_owned(),
        };
        let b1 = bind_hash(&i1, &cap_hash);
        let b2 = bind_hash(&i2, &cap_hash);
        prop_assert_ne!(b1, b2);

        let ann1 = PioAnnouncement::new(&i1, &cap_hash, epoch);
        let ann2 = PioAnnouncement::new(&i2, &cap_hash, epoch);
        let matched = overlap(&[(i1.clone(), cap_hash)], &[ann1, ann2], epoch);
        prop_assert_eq!(matched.len(), 1);
        prop_assert_eq!(matched[0], b1);

        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();
        let rec = reconcile(&local, &remote, 32);
        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();
        prop_assert_eq!(rec.only_local, expected_only_local);
        prop_assert_eq!(rec.only_remote, expected_only_remote);
    }

    #[test]
    fn prop_thin_codec_roundtrip_and_fail_closed_limits(
        sender in any::<[u8; 32]>(),
        stream_id in 1_u64..1_000,
        sequence in 1_u64..10_000,
        timestamp_ms in 1_u64..10_000_000,
        room_id in "[a-z][a-z0-9_-]{1,15}",
        resume in prop::option::of(prop::collection::vec(any::<u8>(), 1..16)),
        epoch in 1_u64..100,
        head_seq in 0_u64..10_000,
    ) {
        let msg = ThinMessage::SubscribeRoom {
            room_id: room_id.clone(),
            resume_token: resume,
        };
        let bytes = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::ControlCritical,
            SyncState::Live,
            &msg,
        )
        .unwrap();
        let (frame, meta, decoded_msg) = decode_thin_frame(&bytes).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, QosTier::ControlCritical);
        prop_assert_eq!(meta.sync_state, SyncState::Live);
        prop_assert_eq!(decoded_msg, msg);

        // JournalHead round-trips cleanly.
        let head = ThinMessage::JournalHead {
            room_id,
            epoch,
            head_seq,
            sync_state: SyncState::Stale.wire(),
        };
        let head_bytes = encode_thin_frame(
            sender,
            stream_id,
            sequence + 1,
            timestamp_ms + 1,
            QosTier::StateReliable,
            SyncState::Stale,
            &head,
        )
        .unwrap();
        let (_f2, meta2, decoded_head) = decode_thin_frame(&head_bytes).unwrap();
        prop_assert_eq!(meta2.sync_state, SyncState::Stale);
        prop_assert_eq!(decoded_head.clone(), head);

        // BulkBackfill QoS is rejected by thin profile.
        prop_assert!(matches!(
            encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                QosTier::BulkBackfill,
                SyncState::Live,
                &decoded_head,
            ),
            Err(ThinCodecError::Invalid(_))
        ));

        // Frames exceeding 1024 bytes fail closed with Oversized before parsing.
        let oversized = vec![0_u8; 1025];
        prop_assert_eq!(decode_thin_frame(&oversized), Err(ThinCodecError::Oversized(1025)));
    }
}
