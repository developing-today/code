//! Cross-module property-based tests for `hosted_graph_sync` x `wire_frame` x
//! `canonical_envelope`.
//!
//! Covers:
//! - `CanonicalEnvelopeV1` -> `FrameV1` -> `wire_frame::carrier::{wrap, unwrap}` across all
//!   four `CarrierClass` framings (`Stream`, `Message`, `Text`, `IdBundle`) coupled with
//!   `HostedGraphSyncCoordinator` custody progression (`saved` -> `pending` -> `accepted` ->
//!   `retained-until`)
//! - Custody monotonicity, `GraphEvent` vs `BackupManifest` kind isolation, P2P frontier
//!   monotonicity, and fail-closed retention commitments
//! - Fail-closed tamper, trailing bytes, reserved extension `0x0000`, and `check_carrier_floor`
//! - `HostedGraphSyncCoordinator` and `CustodyRecord` JSON round-trip invariants

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::custody::CustodyState;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, PayloadV1, check_carrier_floor,
};
use id_sync::hex::hex_encode;
use id_sync::hosted_graph_sync::{HostedGraphSyncCoordinator, TrackedItemKind};
use id_sync::wire_frame::{
    FLAG_ENCRYPTED, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR, carrier,
};
use proptest::prelude::*;

fn build_signed_envelope(
    issuer_seed: u8,
    envelope_id: [u8; 16],
    nonce: u64,
    payload: Vec<u8>,
) -> CanonicalEnvelopeV1 {
    let key = SigningKey::from_bytes(&[issuer_seed.max(1); 32]);
    let issuer = key.verifying_key().to_bytes();
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer,
        audience: AudienceV1::GraphNamespace("hosted-sync-ns".to_owned()),
        reply_route_hash: None,
        capability_proof: CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["graph.write".to_owned()],
            root_expires_at_ms: 0,
            links: Vec::new(),
        },
        body_kind: BodyKindV1::JournalAppend,
        journal_link: None,
        not_before_ms: 0,
        expires_at_ms: 0,
        replay_nonce: nonce,
        payload: PayloadV1::Inline(payload),
    };
    fields.sign(&key).expect("envelope signs")
}

fn wrap_envelope_in_frame(env: &CanonicalEnvelopeV1, seq: u64, ts_ms: u64) -> FrameV1 {
    let env_bytes = env.encode().expect("envelope encodes");
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: FLAG_ENCRYPTED,
        sender: env.fields.issuer,
        recipient: None,
        stream_id: 1,
        sequence: seq,
        timestamp_ms: ts_ms,
        extensions: vec![(0x0020, vec![1, 2, 3])],
        payload: env_bytes,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_canonical_envelope_in_frame_v1_round_trips_all_carriers_and_custody(
        issuer_seed in 1u8..=200u8,
        envelope_id in any::<[u8; 16]>(),
        nonce in 1u64..100_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..256),
        now_ms in 10_000u64..1_000_000u64,
        retention_delta in 1u64..500_000u64,
    ) {
        let env = build_signed_envelope(issuer_seed, envelope_id, nonce, payload);
        env.verify().expect("fresh envelope verifies");
        let content_hash = env.content_hash().expect("content hash");
        let frame = wrap_envelope_in_frame(&env, nonce, now_ms);
        let frame_bytes = frame.encode().expect("frame encodes");

        for class in [
            carrier::CarrierClass::Stream,
            carrier::CarrierClass::Message,
            carrier::CarrierClass::Text,
            carrier::CarrierClass::IdBundle,
        ] {
            let unit = carrier::wrap(class, &frame_bytes).expect("carrier wrap");
            let unwrapped = carrier::unwrap(class, &unit).expect("carrier unwrap");
            prop_assert_eq!(&unwrapped, &frame_bytes);

            let decoded_frame = FrameV1::decode(&unwrapped).expect("frame decodes");
            prop_assert_eq!(decoded_frame.endpoint_kind(), Ok(FrameKind::Direct));

            let decoded_env =
                CanonicalEnvelopeV1::decode(&decoded_frame.payload).expect("envelope decodes");
            decoded_env.verify().expect("decoded envelope verifies");
            prop_assert_eq!(decoded_env.content_hash().expect("hash"), content_hash);
        }

        // Feed the verified envelope content hash into HostedGraphSyncCoordinator.
        let item_id = hex_encode(&content_hash);
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://hosted.example.org");
        let pending = coord.commit_and_queue(item_id.clone(), frame_bytes, now_ms);
        prop_assert_eq!(pending.state, CustodyState::Pending);
        prop_assert_eq!(pending.wire_state(), "pending");

        // Retention before acceptance must fail closed.
        prop_assert!(coord
            .record_retention_commitment(&item_id, "host-a", now_ms + retention_delta, now_ms)
            .is_none());

        // P2P frontier ack advances Pending -> Accepted.
        let accepted = coord
            .record_p2p_frontier_ack(&item_id, "peer-alpha", nonce, now_ms + 1)
            .expect("p2p ack succeeds");
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(accepted.wire_state(), "accepted");

        // Valid future retention commitment advances Accepted -> RetainedUntil and drains outbox.
        let retained_until = now_ms.saturating_add(retention_delta).saturating_add(10);
        let retained = coord
            .record_retention_commitment_for_kind(
                &item_id,
                TrackedItemKind::GraphEvent,
                "host-a",
                retained_until,
                now_ms + 2,
            )
            .expect("retention commitment succeeds");
        prop_assert_eq!(retained.state, CustodyState::RetainedUntil);
        prop_assert_eq!(retained.wire_state(), "retained-until");
        prop_assert_eq!(retained.retained_until_ms, Some(retained_until));
        prop_assert_eq!(coord.pending_count(), 0);
    }

    #[test]
    fn prop_hosted_graph_sync_custody_monotonicity_and_kind_isolation(
        event_count in 1usize..=6usize,
        manifest_seed in any::<[u8; 32]>(),
        seq_a in 1u64..1000u64,
        seq_b in 1u64..1000u64,
        now_ms in 10_000u64..500_000u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-iso", "https://hosted.example.org");

        for i in 0..event_count {
            let id = format!("ev-{i}");
            let saved = coord.record_local_commit(id.clone(), vec![u8::try_from(i).unwrap()], now_ms);
            prop_assert_eq!(saved.state, CustodyState::Saved);

            let pending = coord.queue_for_sync(&id, now_ms + 1).expect("queue succeeds");
            prop_assert_eq!(pending.state, CustodyState::Pending);

            // Idempotent record_local_commit must never downgrade Pending -> Saved.
            let replay = coord.record_local_commit(id.clone(), vec![99], now_ms + 2);
            prop_assert_eq!(replay.state, CustodyState::Pending);
        }

        // Backup manifest lifecycle and kind isolation.
        let mrec = coord.enqueue_backup_manifest(manifest_seed, now_ms);
        prop_assert_eq!(mrec.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(mrec.state, CustodyState::Pending);

        // GraphEvent P2P ack must fail closed on a BackupManifest item.
        prop_assert!(coord
            .record_p2p_frontier_ack(&mrec.item_id, "peer-1", seq_a, now_ms + 1)
            .is_none());

        // BackupManifest acceptance must fail closed on a GraphEvent item (digest won't match kind).
        let accepted_m = coord
            .mark_backup_manifest_accepted(manifest_seed, "host-backup", now_ms + 2)
            .expect("manifest accepts");
        prop_assert_eq!(accepted_m.state, CustodyState::Accepted);

        // Retention with wrong expected_kind fails closed.
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &mrec.item_id,
                TrackedItemKind::GraphEvent,
                "host-backup",
                now_ms + 5000,
                now_ms + 3,
            )
            .is_none());

        // Non-future retention fails closed.
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &mrec.item_id,
                TrackedItemKind::BackupManifest,
                "host-backup",
                now_ms + 3,
                now_ms + 3,
            )
            .is_none());

        // Valid retention, then attempt downgrade must fail closed.
        let ret = coord
            .record_retention_commitment_for_kind(
                &mrec.item_id,
                TrackedItemKind::BackupManifest,
                "host-backup",
                now_ms + 5000,
                now_ms + 3,
            )
            .expect("manifest retention succeeds");
        prop_assert_eq!(ret.retained_until_ms, Some(now_ms + 5000));
        prop_assert!(coord
            .record_retention_commitment_for_kind(
                &mrec.item_id,
                TrackedItemKind::BackupManifest,
                "host-backup",
                now_ms + 4000,
                now_ms + 4,
            )
            .is_none());

        // P2P peer frontier monotonicity across two acks on ev-0.
        let _ = coord.record_p2p_frontier_ack("ev-0", "peer-mono", seq_a, now_ms + 5);
        let _ = coord.record_p2p_frontier_ack("ev-0", "peer-mono", seq_b, now_ms + 6);
        prop_assert_eq!(
            coord.p2p_peer_frontiers().get("peer-mono").copied(),
            Some(seq_a.max(seq_b))
        );

        let summary = coord.summary();
        prop_assert_eq!(
            summary.saved + summary.pending + summary.accepted + summary.retained_until,
            coord.all_custody().len()
        );
    }

    #[test]
    fn prop_wire_frame_and_envelope_fail_closed_on_tamper_trailing_and_carrier_floor(
        issuer_seed in 1u8..=200u8,
        envelope_id in any::<[u8; 16]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        min_tier in 0u8..=4u8,
        encrypted in any::<bool>(),
    ) {
        let mut env = build_signed_envelope(issuer_seed, envelope_id, 7, payload);
        env.signature.0[0] ^= 0x01;
        prop_assert_eq!(env.verify(), Err(EnvelopeError::BadSignature));

        let good_env = build_signed_envelope(issuer_seed, envelope_id, 7, vec![42]);
        let mut frame = wrap_envelope_in_frame(&good_env, 1, 1000);
        let mut bytes = frame.encode().expect("valid frame encodes");
        let trailing_len = trailing.len();
        bytes.extend_from_slice(&trailing);
        prop_assert_eq!(FrameV1::decode(&bytes), Err(FrameError::Trailing(trailing_len)));

        // Reserved extension type 0x0000 is refused.
        frame.extensions.push((0x0000, vec![1]));
        prop_assert_eq!(frame.encode(), Err(FrameError::ReservedExtension));

        // Carrier floor invariants on email (tier 1) and unknown carriers.
        prop_assert!(matches!(
            check_carrier_floor("unknown-carrier", 1, encrypted),
            Err(EnvelopeError::UnknownCarrier(_))
        ));
        let email_res = check_carrier_floor("email", min_tier, encrypted);
        let effective = if encrypted { 3 } else { 1 };
        if effective >= min_tier {
            prop_assert_eq!(email_res, Ok(effective));
        } else {
            prop_assert!(matches!(email_res, Err(EnvelopeError::CarrierDowngrade { .. })), "expected Err(CarrierDowngrade)");
        }
    }

    #[test]
    fn prop_hosted_graph_sync_coordinator_json_round_trip(
        item_count in 1usize..=5usize,
        now_ms in 1_000u64..100_000u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-json", "https://hosted.example.org");
        for i in 0..item_count {
            let id = format!("item-{i}");
            let _ = coord.commit_and_queue(id.clone(), vec![1, 2, 3], now_ms + u64::try_from(i).unwrap());
            if i % 2 == 0 {
                let _ = coord.record_p2p_frontier_ack(&id, "peer-rt", u64::try_from(i + 1).unwrap(), now_ms + 50);
            }
        }
        let json = serde_json::to_string(&coord).expect("serialize coordinator");
        let decoded: HostedGraphSyncCoordinator =
            serde_json::from_str(&json).expect("deserialize coordinator");
        prop_assert_eq!(decoded.summary(), coord.summary());
        prop_assert_eq!(decoded.pending_count(), coord.pending_count());
        prop_assert_eq!(decoded.p2p_peer_frontiers(), coord.p2p_peer_frontiers());
        prop_assert_eq!(decoded, coord);
    }
}
