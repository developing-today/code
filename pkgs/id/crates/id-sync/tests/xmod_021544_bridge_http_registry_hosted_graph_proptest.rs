//! Cross-module property-based tests coupling:
//! - `id_sync::bridge_http`
//! - `id_sync::registry`
//! - `id_sync::hosted_graph_sync`
//!
//! Verifies `registry::{Registry, SignedRegistryList}` inclusion, delisting,
//! tombstone preservation, and signature verification alongside
//! `bridge_http::{B02SnapshotPublisher, PullPosition, PushOutcome}` TTL/wire
//! contracts and `hosted_graph_sync::HostedGraphSyncCoordinator` local-first
//! custody state transitions (`Saved -> Pending`, outbox tracking, and
//! retention commitments).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::bridge::Head;
use id_sync::bridge_http::{
    B02_SNAPSHOT_MAX_TTL_MS, B02SnapshotPublisher, PullPosition, PushOutcome,
};
use id_sync::hosted_graph_sync::{HostedGraphSyncCoordinator, TrackedItemKind};
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

fn make_signed_announcement(
    world_key: &SigningKey,
    name: &str,
    issued_at: u64,
    seq: u64,
) -> SignedAnnouncement {
    let world_id = world_key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: "desc".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["tag".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at + 3600,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(world_key, ann).expect("sign announcement")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Registry` includes a valid `SignedAnnouncement`, publishes a
    /// `SignedRegistryList` that round-trips via `to_bytes`/`from_bytes` and
    /// verifies against `registry_key()`, and delisting replaces the live entry
    /// with a tombstone.
    #[test]
    fn registry_include_publish_roundtrip_and_delist_tombstone(
        reg_seed in 1u8..=100,
        world_seed in 101u8..=200,
        world_name in "[a-z][a-z0-9_-]{1,16}",
        reason in "[a-z ]{3,24}",
        now in 1_000_000u64..1_900_000_000,
    ) {
        let reg_key = SigningKey::from_bytes(&[reg_seed; 32]);
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_id = world_key.verifying_key().to_bytes();

        let mut reg = Registry::new(reg_key.clone(), "open directory").expect("registry init");
        let signed_ann = make_signed_announcement(&world_key, &world_name, now, 1);
        reg.include(signed_ann, now + 1).expect("include announcement");

        let published = reg.publish(now + 2).expect("publish list");
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());
        prop_assert!(published.list.entry(&world_id).is_some());
        prop_assert_eq!(published.list.live_entries(now + 5).count(), 1);

        let bytes = published.to_bytes().expect("encode list");
        let back = SignedRegistryList::from_bytes(&bytes).expect("decode list");
        prop_assert_eq!(&back, &published);

        // Resume from published list, delist world, and verify tombstone replaces live entry.
        let mut resumed = Registry::resume(reg_key, &back).expect("resume registry");
        resumed.delist(world_id, &reason, now + 10).expect("delist world");
        let published2 = resumed.publish(now + 11).expect("publish after delist");
        prop_assert!(published2.list.entry(&world_id).is_none());
        prop_assert!(published2.list.tombstone(&world_id).is_some());
        prop_assert_eq!(published2.list.live_entries(now + 12).count(), 0);
    }

    /// `HostedGraphSyncCoordinator` enforces monotonic local-first custody
    /// progression (`Saved -> Pending`), preserves outbox counts, and pairs
    /// cleanly with `bridge_http::{B02SnapshotPublisher, PullPosition, PushOutcome}`.
    #[test]
    fn hosted_graph_sync_custody_and_bridge_http_snapshot_ttl_bounds(
        item_id in "[a-z0-9_-]{3,20}",
        payload in prop::collection::vec(any::<u8>(), 1..64),
        now_ms in 1_000_000u64..10_000_000,
        ttl_ms in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
        next_seq in 0u64..10_000,
    ) {
        // B02SnapshotPublisher TTL bounds: 0 and > MAX are rejected; valid TTL is due before first publish.
        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS + 1).is_err());
        let publisher = B02SnapshotPublisher::new(ttl_ms).expect("valid TTL");
        prop_assert!(publisher.refresh_due(now_ms));
        prop_assert_eq!(publisher.refresh_due_at_ms(), None);

        // PullPosition::from(&Head) preserves author and next_seq.
        let head = Head {
            author: "deadbeef".to_owned(),
            next_seq,
            head: None,
        };
        let pos = PullPosition::from(&head);
        prop_assert_eq!(pos.author, head.author);
        prop_assert_eq!(pos.next_seq, head.next_seq);

        // PushOutcome JSON deserialization contract.
        let accepted_json = r#"{"kind":"accepted","id":"aa","released":["bb"]}"#;
        let parsed: PushOutcome =
            serde_json::from_str(accepted_json).expect("PushOutcome deserializes");
        prop_assert_eq!(
            parsed,
            PushOutcome::Accepted {
                id: "aa".to_owned(),
                released: vec!["bb".to_owned()],
            }
        );

        // HostedGraphSyncCoordinator local commit -> queue_for_sync -> idempotent re-commit.
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://hosted.example");
        let saved = coord.record_local_commit(&item_id, payload.clone(), now_ms);
        prop_assert_eq!(saved.kind, TrackedItemKind::GraphEvent);
        prop_assert_eq!(saved.wire_state(), "saved");
        prop_assert_eq!(coord.pending_count(), 1);

        let queued = coord
            .queue_for_sync(&item_id, now_ms + 10)
            .expect("queued from Saved");
        prop_assert_eq!(queued.wire_state(), "pending");

        // Re-recording local commit never downgrades Pending back to Saved.
        let after_recommit = coord.record_local_commit(&item_id, payload, now_ms + 20);
        prop_assert_eq!(after_recommit.wire_state(), "pending");
        prop_assert_eq!(coord.custody_of(&item_id).map(|r| r.wire_state()), Some("pending"));
    }
}
