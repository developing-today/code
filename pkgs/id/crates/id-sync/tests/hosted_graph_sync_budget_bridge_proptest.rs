#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based integration tests covering `hosted_graph_sync`,
//! `receive_budget`, and `bridge` in `id-sync`.

use id_sync::bridge::{BridgeLimits, auth_transcript, body_hash_hex, decode_batch, encode_batch};
use id_sync::hosted_graph_sync::{HostedGraphSyncCoordinator, TrackedItemKind};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #[test]
    fn receive_budget_conserves_headroom_and_refuses_atomically(
        max_objects in 1_u64..100,
        max_bytes in 1_u64..10_000,
        requests in proptest::collection::vec((1_u64..25, 1_u64..2_500), 1..30),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut accepted_objects = 0_u64;
        let mut accepted_bytes = 0_u64;
        let mut expected_pauses = 0_u64;

        for (objs, bytes) in requests {
            let before_objs = budget.remaining_objects();
            let before_bytes = budget.remaining_bytes();
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {
                    accepted_objects += objs;
                    accepted_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), before_objs - objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes - bytes);
                }
                Err(pause) => {
                    expected_pauses += 1;
                    // Atomic refusal: neither counter changed.
                    prop_assert_eq!(budget.remaining_objects(), before_objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                    prop_assert!(!pause.code().is_empty());
                }
            }
            prop_assert_eq!(accepted_objects + budget.remaining_objects(), max_objects);
            prop_assert_eq!(accepted_bytes + budget.remaining_bytes(), max_bytes);
            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }

        prop_assert_eq!(metrics.total_pauses(), expected_pauses);
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit)
                + metrics.receive_pause_count(ReceivePause::ByteLimit),
            expected_pauses
        );
    }

    #[test]
    fn bridge_batch_codec_roundtrips_and_enforces_limits(
        events in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..256), 0..24),
        binding_id in "[a-z0-9-]{1,24}",
        nonce_hex in "[0-9a-f]{16,32}",
        context in "[a-z_/]{1,16}",
    ) {
        let wire = encode_batch(&events);
        let default_limits = BridgeLimits::default();
        let decoded = decode_batch(&wire, &default_limits).unwrap();
        prop_assert_eq!(&decoded, &events);

        // Tight max_batch_events bound rejects when exceeded.
        if !events.is_empty() {
            let tight_events = BridgeLimits {
                max_batch_events: events.len() - 1,
                ..BridgeLimits::default()
            };
            prop_assert!(decode_batch(&wire, &tight_events).is_err());
        }

        // Tight max_batch_bytes bound rejects when wire exceeds it.
        if wire.len() > 4 {
            let tight_bytes = BridgeLimits {
                max_batch_bytes: wire.len() - 1,
                ..BridgeLimits::default()
            };
            prop_assert!(decode_batch(&wire, &tight_bytes).is_err());

            // Truncated wire fails closed.
            prop_assert!(decode_batch(&wire[..wire.len() - 1], &default_limits).is_err());
        }

        // body_hash_hex is 64 lowercase hex chars and deterministic; auth_transcript is deterministic.
        let h1 = body_hash_hex(&wire);
        let h2 = body_hash_hex(&wire);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let t1 = auth_transcript(&binding_id, &nonce_hex, &context, &h1);
        let t2 = auth_transcript(&binding_id, &nonce_hex, &context, &h1);
        prop_assert_eq!(t1, t2);
    }

    #[test]
    fn hosted_graph_sync_coordinator_custody_and_frontier_invariants(
        binding_id in "[a-z0-9-]{1,16}",
        item_ids in proptest::collection::hash_set("[a-z0-9-]{2,12}", 1..10),
        manifest_digest in any::<[u8; 32]>(),
        peer_seq_1 in 1_u64..1000,
        peer_seq_2 in 1_u64..1000,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new(binding_id.clone(), "https://bridge.example");
        prop_assert_eq!(coord.binding_id(), binding_id.as_str());
        prop_assert_eq!(coord.pending_count(), 0);

        let ids: Vec<String> = item_ids.into_iter().collect();
        for (idx, id) in ids.iter().enumerate() {
            let rec = coord.commit_and_queue(id.clone(), vec![idx as u8; 8], 1_000 + idx as u64);
            prop_assert_eq!(rec.wire_state(), "pending");
        }
        prop_assert_eq!(coord.pending_count(), ids.len());

        // P2P frontier ack tracks the highest sequence per peer.
        let first = &ids[0];
        let _ = coord.record_p2p_frontier_ack(first, "peer-alpha", peer_seq_1, 2_000).unwrap();
        let _ = coord.record_p2p_frontier_ack(first, "peer-alpha", peer_seq_2, 2_001).unwrap();
        let expected_max = peer_seq_1.max(peer_seq_2);
        prop_assert_eq!(coord.p2p_peer_frontiers().get("peer-alpha").copied(), Some(expected_max));

        // Backup manifest enqueue + accept transitions cleanly.
        let _ = coord.enqueue_backup_manifest(manifest_digest, 3_000);
        let manifest_rec = coord.custody_of_manifest(&manifest_digest).unwrap();
        prop_assert_eq!(manifest_rec.kind, TrackedItemKind::BackupManifest);
        let accepted = coord
            .mark_backup_manifest_accepted(manifest_digest, "https://bridge.example", 3_100)
            .unwrap();
        prop_assert_eq!(accepted.kind, TrackedItemKind::BackupManifest);

        // Unknown item retention commitment returns None.
        prop_assert!(coord.record_retention_commitment("nonexistent-item", "host", 9_999, 4_000).is_none());

        let summary = coord.summary();
        prop_assert_eq!(summary.saved + summary.pending + summary.accepted + summary.retained_until, coord.all_custody().len());
    }
}
