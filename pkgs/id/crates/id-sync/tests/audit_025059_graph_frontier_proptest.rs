//! Property-based tests for `id_sync::graph_frontier` (Run 190, seed `f5be0d4c1aff97bd`).
//!
//! Refs #3796, Refs #13043.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;

use id_core::membership::AuthId;
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::{
    EventStore, MAX_ROSTER_CACHE_ENTRIES, MAX_ROSTER_CACHE_PAYLOAD_BYTES,
};
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn pkey(seed: [u8; 32]) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&seed)
}

fn pkey_hex(key: &p2panda_core::SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn individual(key: &p2panda_core::SigningKey) -> GroupMember<AuthId> {
    let author: AuthorKey = *key.verifying_key().as_bytes();
    GroupMember::Individual(AuthId::Key(author))
}

fn group_op(
    key: &p2panda_core::SigningKey,
    seq: p2panda_core::SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> (Event, Vec<u8>) {
    let body = id_core::membership::body::encode_body(action).unwrap();
    let ext = ChainExt {
        kind: "group.op".to_owned(),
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

fn open_store() -> (tempfile::TempDir, EventStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
    (dir, store)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_malformed_origin_or_group_fails_closed(
        bad_origin in "[^0-9a-fA-F]{1,40}|[0-9a-f]{0,63}|[0-9a-f]{65,80}",
        bad_group in "[^0-9a-fA-F]{1,32}|[0-9a-f]{0,63}",
        valid_seed in any::<[u8; 32]>(),
    ) {
        let (_dir, store) = open_store();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let valid_origin = hex_encode(&valid_seed);
        let valid_group = Hash::digest(b"valid-group").to_string();

        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
    }

    #[test]
    fn prop_unknown_valid_group_hash_authorizes_nobody(
        author_seed in any::<[u8; 32]>(),
        group_input in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let (_dir, store) = open_store();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let origin = pkey_hex(&pkey(author_seed));
        let group = Hash::digest(&group_input).to_string();

        prop_assert!(!frontier.is_authorized(&origin, &group));
        prop_assert_eq!(frontier.roster_len(&group), Some(0));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_created_group_authorizes_initial_members_and_refuses_stranger(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        stranger_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(alice_seed != bob_seed && alice_seed != stranger_seed && bob_seed != stranger_seed);
        let alice = pkey(alice_seed);
        let bob = pkey(bob_seed);
        let stranger = pkey(stranger_seed);

        let (_dir, mut store) = open_store();
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_ev, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_ev.id;
        store.ingest_with_body(&create_ev.bytes, Some(&create_body), 0).unwrap();

        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let group_str = group.to_string();
        let padded_group = format!("  {group_str}\n");

        prop_assert!(frontier.is_authorized(&pkey_hex(&alice), &group_str));
        prop_assert!(frontier.is_authorized(&pkey_hex(&bob), &group_str));
        prop_assert!(frontier.is_authorized(&pkey_hex(&alice), &padded_group));
        prop_assert!(!frontier.is_authorized(&pkey_hex(&stranger), &group_str));
        prop_assert_eq!(frontier.roster_len(&group_str), Some(2));
        prop_assert_eq!(frontier.roster_len(&padded_group), Some(2));
    }

    #[test]
    fn prop_live_add_and_remove_through_shared_store_updates_cloned_frontier(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(alice_seed != bob_seed);
        let alice = pkey(alice_seed);
        let bob = pkey(bob_seed);

        let (_dir, mut store) = open_store();
        let create = GroupAction::Create {
            initial_members: vec![(individual(&alice), Access::manage())],
        };
        let (create_ev, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_ev.id;
        store.ingest_with_body(&create_ev.bytes, Some(&create_body), 0).unwrap();

        let shared = SharedEventStore::new(store);
        let f1 = GraphFrontier::new(shared.clone());
        let f2 = f1.clone();
        let group_str = group.to_string();

        prop_assert!(f1.is_authorized(&pkey_hex(&alice), &group_str));
        prop_assert!(!f1.is_authorized(&pkey_hex(&bob), &group_str));
        prop_assert_eq!(f2.roster_len(&group_str), Some(1));

        // Add Bob through shared handle; both clones observe the addition.
        let add_bob = GroupAction::Add {
            member: individual(&bob),
            access: Access::read(),
        };
        let (add_ev, add_body) = group_op(&alice, 1, Some(group), vec![group], Some(group), &add_bob);
        shared.ingest(&add_ev.bytes, Some(&add_body), 0).unwrap();
        prop_assert!(f1.is_authorized(&pkey_hex(&bob), &group_str));
        prop_assert!(f2.is_authorized(&pkey_hex(&bob), &group_str));
        prop_assert_eq!(f1.roster_len(&group_str), Some(2));

        // Remove Bob through shared handle; both clones immediately refuse Bob.
        let rem_bob = GroupAction::Remove {
            member: individual(&bob),
        };
        let (rem_ev, rem_body) = group_op(&alice, 2, Some(add_ev.id), vec![add_ev.id], Some(group), &rem_bob);
        shared.ingest(&rem_ev.bytes, Some(&rem_body), 0).unwrap();
        prop_assert!(f1.is_authorized(&pkey_hex(&alice), &group_str));
        prop_assert!(!f1.is_authorized(&pkey_hex(&bob), &group_str));
        prop_assert!(!f2.is_authorized(&pkey_hex(&bob), &group_str));
        prop_assert_eq!(f2.roster_len(&group_str), Some(1));
    }

    #[test]
    fn prop_roster_cache_observability_stays_within_declared_bounds(
        probe_count in 1usize..=8,
        salt in any::<u64>(),
    ) {
        let (_dir, store) = open_store();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let origin = pkey_hex(&pkey([1u8; 32]));

        for i in 0..probe_count {
            let group = Hash::digest((salt.wrapping_add(i as u64)).to_be_bytes()).to_string();
            prop_assert!(!frontier.is_authorized(&origin, &group));
        }

        prop_assert!(frontier.roster_cache_entries() <= MAX_ROSTER_CACHE_ENTRIES);
        prop_assert!(frontier.roster_cache_payload_bytes() <= MAX_ROSTER_CACHE_PAYLOAD_BYTES);
        prop_assert!(frontier.store().read(|s| Ok(s.roster_cache_entries())).unwrap() == frontier.roster_cache_entries());
    }
}
