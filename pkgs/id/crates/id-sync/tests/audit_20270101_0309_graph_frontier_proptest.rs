#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_sync::graph_frontier::GraphFrontier`].

use id_core::membership::AuthId;
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;
use proptest::prelude::*;
use std::fmt::Write as _;

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn pkey(seed: u8) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&[seed; 32])
}

fn pkey_id(key: &p2panda_core::SigningKey) -> String {
    to_hex(key.verifying_key().as_bytes())
}

fn author(key: &p2panda_core::SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &p2panda_core::SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author(key)))
}

fn group_op(
    key: &p2panda_core::SigningKey,
    seq: p2panda_core::SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> (Event, Vec<u8>) {
    let body = id_core::membership::body::encode_body(action).expect("encode group action");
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
    let event = sign(key, seq, backlink, Some(&body), ext).expect("sign group op");
    (event, body)
}

proptest! {
    #[test]
    fn malformed_origin_or_group_always_fails_closed(
        bad_origin in "[^0-9a-fA-F]{0,32}",
        bad_group in "[g-zG-Z_-]{0,32}",
        valid_key in any::<[u8; 32]>(),
        group_seed in any::<[u8; 16]>(),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).expect("open store");
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        let valid_origin = to_hex(&valid_key);
        let valid_group = Hash::digest(group_seed).to_string();

        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
    }

    #[test]
    fn unknown_valid_group_authorizes_nobody_and_reports_zero_len(
        author_bytes in any::<[u8; 32]>(),
        group_seed in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).expect("open store");
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        let origin = to_hex(&author_bytes);
        let group = Hash::digest(group_seed).to_string();

        prop_assert!(!frontier.is_authorized(&origin, &group));
        prop_assert_eq!(frontier.roster_len(&group), Some(0));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn dynamic_add_and_remove_reflected_through_shared_store(
        base_seed in 1u8..=200,
    ) {
        let alice = pkey(base_seed);
        let bob = pkey(base_seed + 1);
        let carol = pkey(base_seed + 2);
        let stranger = pkey(base_seed + 3);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).expect("open store");
        let shared = SharedEventStore::new(store);
        let frontier = GraphFrontier::new(shared.clone());

        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_ev, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_ev.id;
        let group_text = group.to_string();
        shared
            .ingest(&create_ev.bytes, Some(&create_body), 0)
            .expect("ingest create");

        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(frontier.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&carol), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&stranger), &group_text));
        prop_assert_eq!(frontier.roster_len(&group_text), Some(2));
        prop_assert_eq!(frontier.roster_len(&format!("  {group_text}\n")), Some(2));

        // Add Carol.
        let add_carol = GroupAction::Add {
            member: individual(&carol),
            access: Access::read(),
        };
        let (add_ev, add_body) =
            group_op(&alice, 1, Some(group), vec![group], Some(group), &add_carol);
        shared
            .ingest(&add_ev.bytes, Some(&add_body), 0)
            .expect("ingest add");
        prop_assert!(frontier.is_authorized(&pkey_id(&carol), &group_text));
        prop_assert_eq!(frontier.roster_len(&group_text), Some(3));

        // Remove Bob.
        let remove_bob = GroupAction::Remove {
            member: individual(&bob),
        };
        let (rem_ev, rem_body) = group_op(
            &alice,
            2,
            Some(add_ev.id),
            vec![add_ev.id],
            Some(group),
            &remove_bob,
        );
        shared
            .ingest(&rem_ev.bytes, Some(&rem_body), 0)
            .expect("ingest remove");
        prop_assert!(!frontier.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(frontier.is_authorized(&pkey_id(&carol), &group_text));
        prop_assert_eq!(frontier.roster_len(&group_text), Some(2));

        let expected_entries = frontier
            .store()
            .read(|s| Ok(s.roster_cache_entries()))
            .expect("read entries");
        let expected_bytes = shared
            .read(|s| Ok(s.roster_cache_payload_bytes()))
            .expect("read bytes");
        prop_assert_eq!(frontier.roster_cache_entries(), expected_entries);
        prop_assert_eq!(frontier.roster_cache_payload_bytes(), expected_bytes);
    }
}
