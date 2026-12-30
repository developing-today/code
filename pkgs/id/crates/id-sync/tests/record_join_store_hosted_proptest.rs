//! Property-based tests for `federation::record_join`,
//! `federation::record_store` wire codecs, and `hosted_graph_sync`.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_core::custody::CustodyState;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, encode_envelope,
};
use id_sync::federation::slices::b32_ingest_gate::{IngressPath, sign_envelope};
use id_sync::hosted_graph_sync::{HostedGraphSyncCoordinator, TrackedItemKind};
use proptest::prelude::*;

proptest! {
    #[test]
    fn record_join_fails_closed_on_mismatched_and_non_envelope_bytes(
        body in prop::collection::vec(any::<u8>(), 0..64),
        vk in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
    ) {
        let actual_hash = *blake3::hash(&body).as_bytes();
        let mut wrong_hash = actual_hash;
        wrong_hash[0] ^= 0xFF;

        prop_assert_eq!(
            check_join(&wrong_hash, &vk, &object_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
        prop_assert!(!is_joined_record(&wrong_hash, &body));

        // Even with a matching event_id hash, arbitrary bytes are not a valid signed record
        let res = check_join(&actual_hash, &vk, &object_id, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }

    #[test]
    fn record_store_envelope_and_version_record_codec_roundtrip(
        signer_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 1u64..100_000,
        admitted_at in 1u64..100_000,
        path_idx in 0usize..5,
        source in "[a-z0-9_-]{1,24}",
    ) {
        let sk = SigningKey::from_bytes(&signer_seed);
        let env = sign_envelope(&sk, "signer-node", "sync-scope", &payload, event_id, issued_at);

        let env_bytes = encode_envelope(&env);
        let decoded_env = decode_envelope(&env_bytes).unwrap();
        prop_assert_eq!(decoded_env, env.clone());

        // Truncated envelope bytes fail with RecordStoreError::Decode
        prop_assert!(matches!(
            decode_envelope(&env_bytes[..env_bytes.len() / 2]),
            Err(RecordStoreError::Decode(_))
        ));

        let vrec = VersionRecord {
            envelope: env,
            path: IngressPath::ALL[path_idx],
            source,
            admitted_at,
        };
        let vrec_bytes = vrec.encode();
        let decoded_vrec = VersionRecord::decode(&vrec_bytes).unwrap();
        prop_assert_eq!(decoded_vrec, vrec);

        // Corrupted domain prefix fails with RecordStoreError::Decode
        let mut bad_domain = vrec_bytes;
        bad_domain[0] ^= 0xFF;
        prop_assert!(matches!(
            VersionRecord::decode(&bad_domain),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn hosted_graph_sync_custody_lifecycle_and_summary_invariants(
        event_bytes in prop::collection::vec(any::<u8>(), 1..64),
        manifest_digest in any::<[u8; 32]>(),
        t0 in 1_000u64..100_000,
        frontier_seq in 1u64..10_000,
        retain_delta in 1_000u64..86_400_000,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://hosted.example");
        prop_assert_eq!(coord.pending_count(), 0);

        let rec = coord.commit_and_queue("ev-1", event_bytes, t0);
        prop_assert_eq!(rec.kind, TrackedItemKind::GraphEvent);
        prop_assert_eq!(rec.state, CustodyState::Pending);
        prop_assert_eq!(rec.wire_state(), "pending");
        prop_assert_eq!(coord.pending_count(), 1);

        // P2P frontier ack advances custody to Accepted
        let acked = coord.record_p2p_frontier_ack("ev-1", "peer-1", frontier_seq, t0 + 10).unwrap();
        prop_assert_eq!(acked.state, CustodyState::Accepted);
        prop_assert_eq!(coord.p2p_peer_frontiers().get("peer-1"), Some(&frontier_seq));

        // Backup manifest enqueue -> accept -> retention commitment
        let m_pending = coord.enqueue_backup_manifest(manifest_digest, t0 + 20);
        prop_assert_eq!(m_pending.kind, TrackedItemKind::BackupManifest);
        prop_assert_eq!(m_pending.state, CustodyState::Pending);

        let m_acc = coord.mark_backup_manifest_accepted(manifest_digest, "https://hosted.example", t0 + 30).unwrap();
        prop_assert_eq!(m_acc.state, CustodyState::Accepted);

        let m_ret = coord.record_retention_commitment(
            &m_acc.item_id,
            "https://hosted.example",
            t0 + retain_delta,
            t0 + 40,
        ).unwrap();
        prop_assert_eq!(m_ret.state, CustodyState::RetainedUntil);
        prop_assert_eq!(m_ret.retained_until_ms, Some(t0 + retain_delta));

        let summary = coord.summary();
        prop_assert_eq!(summary.saved + summary.pending + summary.accepted + summary.retained_until, coord.all_custody().len());
        prop_assert_eq!(summary.accepted, 1);
        prop_assert_eq!(summary.retained_until, 1);
    }
}
