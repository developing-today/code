//! Property-based audit tests for `id_sync::graph_frontier` (run 20261226-131921).
//!
//! Covers fail-closed identifier parsing for arbitrary malformed origin and
//! group strings, whitespace-trimmed group hashes, roster cache observability
//! (`roster_len`, `roster_cache_entries`, `roster_cache_payload_bytes`), and
//! live membership add/remove propagation across cloned `GraphFrontier`
//! handles sharing the same `SharedEventStore<EventStore>`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::{AuthId, body::encode_body};
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use std::fmt::Write as _;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::{Hash, SeqNum, SigningKey};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn key_hex(key: &SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn author(key: &SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author(key)))
}

fn build_group_op(
    key: &SigningKey,
    seq: SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> (Event, Vec<u8>) {
    let body = encode_body(action).unwrap();
    let ext = ChainExt {
        kind: String::from("group.op"),
        group,
        after,
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    let event = sign(key, seq, backlink, Some(&body), ext).unwrap();
    (event, body)
}

fn open_store_with_creator(
    creator: &SigningKey,
) -> (tempfile::TempDir, SharedEventStore<EventStore>, Hash) {
    let dir = tempfile::tempdir().unwrap();
    let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
    let create = GroupAction::Create {
        initial_members: vec![(individual(creator), Access::manage())],
    };
    let (create_event, create_body) = build_group_op(creator, 0, None, Vec::new(), None, &create);
    let group = create_event.id;
    store
        .ingest_with_body(&create_event.bytes, Some(&create_body), 0)
        .unwrap();
    (dir, SharedEventStore::new(store), group)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// The group creator is authorized and counted in `roster_len`, while any
    /// distinct random key or unknown group hash is denied fail-closed.
    #[test]
    fn creator_authorized_and_non_members_or_unknown_groups_denied(
        creator_seed in prop::array::uniform32(any::<u8>()),
        outsider_seed in prop::array::uniform32(any::<u8>()),
        other_group_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(creator_seed != outsider_seed);
        let creator = SigningKey::from_bytes(&creator_seed);
        let outsider = SigningKey::from_bytes(&outsider_seed);
        let (_dir, shared, group) = open_store_with_creator(&creator);
        let frontier = GraphFrontier::new(shared);

        let group_hex = group.to_hex();
        let creator_hex = key_hex(&creator);
        let outsider_hex = key_hex(&outsider);

        prop_assert!(frontier.is_authorized(&creator_hex, &group_hex));
        prop_assert!(!frontier.is_authorized(&outsider_hex, &group_hex));
        prop_assert_eq!(frontier.roster_len(&group_hex), Some(1));
        prop_assert!(frontier.roster_cache_entries() >= 1);
        prop_assert!(frontier.roster_cache_payload_bytes() > 0);

        let other_group = Hash::from_bytes(other_group_bytes);
        if other_group != group {
            let other_hex = other_group.to_hex();
            prop_assert!(!frontier.is_authorized(&creator_hex, &other_hex));
            prop_assert_eq!(frontier.roster_len(&other_hex), Some(0));
        }
    }

    /// Surrounding whitespace on a valid group hash is trimmed consistently by
    /// both `is_authorized` and `roster_len`, while malformed origin or group
    /// strings always fail closed without panicking.
    #[test]
    fn whitespace_trim_and_malformed_identifiers_fail_closed(
        creator_seed in prop::array::uniform32(any::<u8>()),
        bad_origin in "[^0-9a-fA-F]{1,48}|[0-9a-f]{1,63}",
        bad_group in "[^0-9a-fA-F]{1,48}|[0-9a-f]{1,63}",
    ) {
        let creator = SigningKey::from_bytes(&creator_seed);
        let (_dir, shared, group) = open_store_with_creator(&creator);
        let frontier = GraphFrontier::new(shared);

        let group_hex = group.to_hex();
        let padded_group = format!("  {group_hex}\t\n");
        let creator_hex = key_hex(&creator);

        prop_assert!(frontier.is_authorized(&creator_hex, &padded_group));
        prop_assert_eq!(frontier.roster_len(&padded_group), Some(1));

        prop_assert!(!frontier.is_authorized(&bad_origin, &group_hex));
        prop_assert!(!frontier.is_authorized(&creator_hex, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
    }

    /// Cloned `GraphFrontier` handles share the underlying store and observe
    /// live member additions and removals immediately upon ingest.
    #[test]
    fn cloned_frontier_observes_live_member_add_and_remove(
        creator_seed in prop::array::uniform32(any::<u8>()),
        member_seed in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(creator_seed != member_seed);
        let creator = SigningKey::from_bytes(&creator_seed);
        let member = SigningKey::from_bytes(&member_seed);
        let (_dir, shared, group) = open_store_with_creator(&creator);

        let frontier_a = GraphFrontier::new(shared);
        let frontier_b = frontier_a.clone();
        let group_hex = group.to_hex();
        let member_hex = key_hex(&member);

        prop_assert!(!frontier_b.is_authorized(&member_hex, &group_hex));
        prop_assert_eq!(frontier_b.roster_len(&group_hex), Some(1));

        let add = GroupAction::Add {
            member: individual(&member),
            access: Access::write(),
        };
        let (add_event, add_body) =
            build_group_op(&creator, 1, Some(group), vec![group], Some(group), &add);
        frontier_a
            .store()
            .ingest(&add_event.bytes, Some(&add_body), 10)
            .unwrap();

        prop_assert!(frontier_b.is_authorized(&member_hex, &group_hex));
        prop_assert_eq!(frontier_b.roster_len(&group_hex), Some(2));

        let remove = GroupAction::Remove {
            member: individual(&member),
        };
        let (rem_event, rem_body) = build_group_op(
            &creator,
            2,
            Some(add_event.id),
            vec![add_event.id],
            Some(group),
            &remove,
        );
        frontier_a
            .store()
            .ingest(&rem_event.bytes, Some(&rem_body), 20)
            .unwrap();

        prop_assert!(!frontier_b.is_authorized(&member_hex, &group_hex));
        prop_assert_eq!(frontier_b.roster_len(&group_hex), Some(1));
    }
}
