#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    missing_docs
)]

//! Property-based tests for `id_sync::graph_frontier` (#3796, #13043).
//!
//! Covers fail-closed identifier parsing, resolved roster membership across
//! add/remove operations, and shared-store cache invalidation on live ingest.

use id_core::membership::AuthId;
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::hex::hex_encode;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::{Hash, SeqNum, SigningKey};
use proptest::prelude::*;

fn pkey(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pkey_id(key: &SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn author(key: &SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author(key)))
}

fn group_op(
    key: &SigningKey,
    seq: SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> (Event, Vec<u8>) {
    let body = id_core::membership::body::encode_body(action).unwrap();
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn malformed_origin_or_group_fails_closed(
        bad_origin in "[g-z]{1,40}",
        bad_group in "[g-z]{1,40}",
        seed in 1_u8..=200_u8,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        let valid_origin = pkey_id(&pkey(seed));
        let unknown_group = Hash::digest(bad_group.as_bytes()).to_string();

        prop_assert!(!frontier.is_authorized(&bad_origin, &unknown_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &unknown_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
        prop_assert_eq!(frontier.roster_len(&unknown_group).unwrap_or(0), 0);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn resolved_roster_tracks_add_and_live_remove(
        base_seed in 1_u8..=100_u8,
        extra_members in 1_usize..=3_usize,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();

        let admin = pkey(base_seed);
        let mut initial_members = vec![(individual(&admin), Access::manage())];
        let mut peers = Vec::with_capacity(extra_members);
        for idx in 0..extra_members {
            let member = pkey(base_seed.wrapping_add(1).wrapping_add(u8::try_from(idx).unwrap()));
            initial_members.push((individual(&member), Access::read()));
            peers.push(member);
        }
        let stranger = pkey(base_seed.wrapping_add(80));

        let create = GroupAction::Create { initial_members };
        let (create_event, create_body) = group_op(&admin, 0, None, Vec::new(), None, &create);
        let group = create_event.id;
        store
            .ingest_with_body(&create_event.bytes, Some(&create_body), 0)
            .unwrap();
        prop_assert!(store.event_applied(&group).unwrap());

        let shared = SharedEventStore::new(store);
        let frontier = GraphFrontier::new(shared.clone());
        let group_text = group.to_string();

        prop_assert_eq!(frontier.roster_len(&group_text), Some(extra_members + 1));
        prop_assert!(frontier.is_authorized(&pkey_id(&admin), &group_text));
        for peer in &peers {
            prop_assert!(frontier.is_authorized(&pkey_id(peer), &group_text));
        }
        prop_assert!(!frontier.is_authorized(&pkey_id(&stranger), &group_text));

        // Live removal via shared handle invalidates the memoized roster (#13043).
        let removed = &peers[0];
        let remove_action = GroupAction::Remove {
            member: individual(removed),
        };
        let (remove_event, remove_body) = group_op(
            &admin,
            1,
            Some(group),
            vec![group],
            Some(group),
            &remove_action,
        );
        shared
            .ingest(&remove_event.bytes, Some(&remove_body), 0)
            .unwrap();

        prop_assert!(!frontier.is_authorized(&pkey_id(removed), &group_text));
        prop_assert!(frontier.is_authorized(&pkey_id(&admin), &group_text));
        prop_assert_eq!(frontier.roster_len(&group_text), Some(extra_members));
    }
}
