//! Cross-module property-based tests for `lan_ticket`, `hosted_graph_sync`,
//! and `graph_frontier` (Run 35, 20261223-150128).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::hosted_graph_sync::{HostedGraphSyncCoordinator, TrackedItemKind};
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, SHAPE2_TICKET_DOMAIN,
    SHAPE2_TICKET_URI_PREFIX, Shape2Ticket,
};
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `HostedGraphSyncCoordinator` enforces monotonic P2P frontier tracking,
    /// `Saved -> Pending -> Accepted -> RetainedUntil` progression, and
    /// fail-closed retention validation (rejecting expired or downgraded
    /// `retained_until_ms`).
    #[test]
    fn hosted_graph_sync_commit_queue_p2p_ack_and_retention_invariants(
        item_id in "[a-z0-9_-]{1,16}",
        payload in prop::collection::vec(any::<u8>(), 1..32),
        seq1 in 1u64..10_000,
        seq2 in 1u64..10_000,
        now_ms in 1_000u64..1_000_000,
        delta1 in 1u64..50_000,
        delta2 in 1u64..50_000,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://host.example");
        prop_assert_eq!(coord.binding_id(), "bind-1");
        prop_assert_eq!(coord.hosted_url(), "https://host.example");

        let queued = coord.commit_and_queue(item_id.clone(), payload, now_ms);
        prop_assert_eq!(queued.kind, TrackedItemKind::GraphEvent);
        prop_assert_eq!(coord.pending_count(), 1);
        prop_assert_eq!(coord.summary().pending, 1);

        // Retention before Accepted must fail closed.
        prop_assert!(
            coord
                .record_retention_commitment(&item_id, "host-a", now_ms + delta1, now_ms)
                .is_none()
        );

        // P2P frontier ack advances peer frontier monotonically and upgrades to Accepted.
        let ack1 = coord
            .record_p2p_frontier_ack(&item_id, "peer-a", seq1, now_ms + 1)
            .expect("graph event ack succeeds");
        prop_assert_eq!(ack1.peer_or_host.as_deref(), Some("peer-a"));
        let _ = coord.record_p2p_frontier_ack(&item_id, "peer-a", seq2, now_ms + 2);
        prop_assert_eq!(
            coord.p2p_peer_frontiers().get("peer-a").copied(),
            Some(seq1.max(seq2))
        );

        // Retention with retained_until_ms <= now_ms must fail closed.
        prop_assert!(
            coord
                .record_retention_commitment(&item_id, "host-a", now_ms, now_ms)
                .is_none()
        );

        // Valid retention succeeds and removes item from outbox.
        let t1 = now_ms + delta1;
        let ret1 = coord
            .record_retention_commitment(&item_id, "host-a", t1, now_ms)
            .expect("valid retention succeeds");
        prop_assert_eq!(ret1.retained_until_ms, Some(t1));
        prop_assert_eq!(coord.pending_count(), 0);

        // Downgrading retention expiry fails closed; extending succeeds.
        if delta1 > 1 {
            prop_assert!(
                coord
                    .record_retention_commitment(&item_id, "host-a", t1 - 1, now_ms)
                    .is_none()
            );
        }
        let t2 = t1 + delta2;
        let ret2 = coord
            .record_retention_commitment(&item_id, "host-a", t2, now_ms)
            .expect("extending retention succeeds");
        prop_assert_eq!(ret2.retained_until_ms, Some(t2));
    }

    /// `HostedGraphSyncCoordinator::enqueue_backup_manifest` is idempotent on
    /// duplicate digests, and `mark_backup_manifest_accepted` clears the outbox
    /// and reconciles `summary()` counts.
    #[test]
    fn hosted_graph_sync_backup_manifest_lifecycle_and_summary_counts(
        digests in prop::collection::vec(any::<[u8; 32]>(), 1..8),
        now_ms in 1_000u64..1_000_000,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-2", "https://host.example");
        let mut unique: Vec<[u8; 32]> = Vec::new();
        for d in digests {
            let r1 = coord.enqueue_backup_manifest(d, now_ms);
            let r2 = coord.enqueue_backup_manifest(d, now_ms + 5);
            prop_assert_eq!(r1, r2);
            if !unique.contains(&d) {
                unique.push(d);
            }
        }
        let sum_pending = coord.summary();
        prop_assert_eq!(sum_pending.pending, unique.len());
        prop_assert_eq!(sum_pending.outbox_len, unique.len());
        prop_assert_eq!(coord.all_custody().len(), unique.len());

        for d in &unique {
            let acc = coord
                .mark_backup_manifest_accepted(*d, "backup-host", now_ms + 10)
                .expect("manifest accepted");
            prop_assert_eq!(acc.kind, TrackedItemKind::BackupManifest);
            prop_assert!(coord.custody_of_manifest(d).is_some());
        }
        let sum_done = coord.summary();
        prop_assert_eq!(sum_done.pending, 0);
        prop_assert_eq!(sum_done.outbox_len, 0);
        prop_assert_eq!(sum_done.accepted, unique.len());
    }

    /// `LanGameDirectory::new` clamps capacity >= 1, starts empty, and
    /// `Shape2Ticket::from_uri` rejects URIs missing `SHAPE2_TICKET_URI_PREFIX`
    /// or carrying invalid payloads.
    #[test]
    fn lan_ticket_uri_prefix_rejection_and_directory_capacity_invariants(
        cap in 0usize..512,
        now_ms in any::<u64>(),
        garbage in "[a-zA-Z0-9_-]{0,40}",
    ) {
        prop_assert!(!SHAPE2_TICKET_DOMAIN.is_empty());
        prop_assert!(DEFAULT_LAN_DIRECTORY_CAPACITY >= 1);

        let mut dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap.max(1));
        prop_assert!(dir.is_empty());
        prop_assert_eq!(dir.len(), 0);
        prop_assert_eq!(dir.evict_expired(now_ms), 0);

        // Missing prefix must fail.
        if !garbage.starts_with(SHAPE2_TICKET_URI_PREFIX) {
            prop_assert!(Shape2Ticket::from_uri(&garbage, Some(now_ms)).is_err());
        }
        // Prefix + invalid payload must fail.
        let prefixed = format!("{SHAPE2_TICKET_URI_PREFIX}{garbage}");
        prop_assert!(Shape2Ticket::from_uri(&prefixed, Some(now_ms)).is_err());
    }

    /// `GraphFrontier` fails closed (`false`) on arbitrary malformed hex
    /// origins and non-hash group strings.
    #[test]
    fn graph_frontier_fails_closed_on_malformed_hex_and_group(
        origin in "[g-zG-Z0-9_-]{0,63}",
        group in "[g-zG-Z0-9_-]{0,63}",
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).expect("open store");
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        prop_assert!(!frontier.is_authorized(&origin, &group));
    }
}
