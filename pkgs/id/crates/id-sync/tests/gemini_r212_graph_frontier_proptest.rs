//! Property-based tests for `id_sync::graph_frontier` (Refs #3796, Refs #13043, Refs #5534).
//!
//! Verifies fail-closed authorization on malformed origin/group identifiers,
//! live roster resolution across group creation, member additions, and member
//! removals with whitespace trimming, cache accounting, and shared-store
//! visibility across cloned `GraphFrontier` handles.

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

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn pkey(seed: u8) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&[seed; 32])
}

fn pkey_id(key: &p2panda_core::SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn author(key: &p2panda_core::SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &p2panda_core::SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author(key)))
}

fn build_group_op(
    key: &p2panda_core::SigningKey,
    seq: p2panda_core::SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> Result<(Event, Vec<u8>), TestCaseError> {
    let body = id_core::membership::body::encode_body(action)
        .map_err(|err| TestCaseError::fail(format!("encode_body failed: {err}")))?;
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
    let event = sign(key, seq, backlink, Some(&body), ext)
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
    Ok((event, body))
}

fn open_store() -> Result<(tempfile::TempDir, EventStore), TestCaseError> {
    let dir = tempfile::tempdir()
        .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;
    Ok((dir, store))
}

fn ingest_op(
    store: &mut EventStore,
    event: &Event,
    body: &[u8],
) -> Result<(), TestCaseError> {
    store
        .ingest_with_body(&event.bytes, Some(body), 0)
        .map_err(|err| TestCaseError::fail(format!("ingest_with_body failed: {err}")))?;
    Ok(())
}

fn non_hex_or_short_string() -> impl Strategy<Value = String> {
    prop_oneof![
        proptest::collection::vec(proptest::char::range('g', 'z'), 1..70)
            .prop_map(|chars| chars.into_iter().collect::<String>()),
        proptest::collection::vec(proptest::char::range('a', 'f'), 0..63)
            .prop_map(|chars| chars.into_iter().collect::<String>()),
        proptest::collection::vec(proptest::char::range('a', 'f'), 65..80)
            .prop_map(|chars| chars.into_iter().collect::<String>()),
    ]
}

fn ascii_ws() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop_oneof![Just(' '), Just('\t'), Just('\n')], 0..4)
        .prop_map(|chars| chars.into_iter().collect::<String>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn fail_closed_on_malformed_origin_or_group_without_mutating_cache(
        bad_origin in non_hex_or_short_string(),
        bad_group in non_hex_or_short_string(),
        valid_seed in 1u8..250,
    ) {
        let (_dir, store) = open_store()?;
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let good_origin = pkey_id(&pkey(valid_seed));

        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));
        prop_assert!(!frontier.is_authorized(&good_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
        prop_assert_eq!(frontier.roster_cache_entries(), 0);
        prop_assert_eq!(frontier.roster_cache_payload_bytes(), 0);
    }

    #[test]
    fn resolved_roster_authorizes_added_and_denies_removed_members_with_trimming(
        seeds in proptest::collection::btree_set(1u8..250, 4..=4),
        lead_ws in ascii_ws(),
        trail_ws in ascii_ws(),
    ) {
        let seed_vec: Vec<u8> = seeds.into_iter().collect();
        let alice = pkey(seed_vec[0]);
        let bob = pkey(seed_vec[1]);
        let carol = pkey(seed_vec[2]);
        let dave = pkey(seed_vec[3]);

        let (_dir, mut store) = open_store()?;
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_event, create_body) =
            build_group_op(&alice, 0, None, vec![], None, &create)?;
        let group = create_event.id;
        ingest_op(&mut store, &create_event, &create_body)?;

        let add_carol = GroupAction::Add {
            member: individual(&carol),
            access: Access::read(),
        };
        let (add_event, add_body) = build_group_op(
            &alice,
            1,
            Some(group),
            vec![group],
            Some(group),
            &add_carol,
        )?;
        ingest_op(&mut store, &add_event, &add_body)?;

        let shared = SharedEventStore::new(store);
        let frontier = GraphFrontier::new(shared.clone());
        let group_str = group.to_string();
        let padded_group = format!("{lead_ws}{group_str}{trail_ws}");

        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_str));
        prop_assert!(frontier.is_authorized(&pkey_id(&bob), &padded_group));
        prop_assert!(frontier.is_authorized(&pkey_id(&carol), &padded_group));
        prop_assert!(!frontier.is_authorized(&pkey_id(&dave), &group_str));
        prop_assert_eq!(frontier.roster_len(&padded_group), Some(3));
        prop_assert!(frontier.roster_cache_entries() >= 1);
        prop_assert!(frontier.roster_cache_payload_bytes() > 0);

        // Remove Carol via the shared store and verify the frontier observes the update.
        let remove_carol = GroupAction::Remove {
            member: individual(&carol),
        };
        let (rem_event, rem_body) = build_group_op(
            &alice,
            2,
            Some(add_event.id),
            vec![add_event.id],
            Some(group),
            &remove_carol,
        )?;
        shared
            .write(|s| {
                s.ingest_with_body(&rem_event.bytes, Some(&rem_body), 0)?;
                Ok(())
            })
            .map_err(|err| TestCaseError::fail(format!("shared write failed: {err}")))?;

        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_str));
        prop_assert!(frontier.is_authorized(&pkey_id(&bob), &group_str));
        prop_assert!(!frontier.is_authorized(&pkey_id(&carol), &group_str));
        prop_assert!(!frontier.is_authorized(&pkey_id(&dave), &group_str));
        prop_assert_eq!(frontier.roster_len(&group_str), Some(2));
    }

    #[test]
    fn unknown_valid_hash_group_denies_all_and_reports_empty_or_none_roster(
        origin_seed in 1u8..250,
        hash_bytes in proptest::array::uniform32(any::<u8>()),
    ) {
        let (_dir, store) = open_store()?;
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let origin_hex = pkey_id(&pkey(origin_seed));
        let unknown_group = Hash::from_bytes(hash_bytes).to_string();

        prop_assert!(!frontier.is_authorized(&origin_hex, &unknown_group));
        prop_assert_eq!(frontier.roster_len(&unknown_group).unwrap_or(0), 0);
    }

    #[test]
    fn cloned_frontier_shares_underlying_store_and_debug_format(
        seeds in proptest::collection::btree_set(1u8..250, 3..=3),
    ) {
        let seed_vec: Vec<u8> = seeds.into_iter().collect();
        let alice = pkey(seed_vec[0]);
        let bob = pkey(seed_vec[1]);
        let carol = pkey(seed_vec[2]);

        let (_dir, store) = open_store()?;
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let cloned = frontier.clone();

        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_event, create_body) =
            build_group_op(&alice, 0, None, vec![], None, &create)?;
        let group = create_event.id;
        let group_str = group.to_string();

        frontier
            .store()
            .write(|s| {
                s.ingest_with_body(&create_event.bytes, Some(&create_body), 0)?;
                Ok(())
            })
            .map_err(|err| TestCaseError::fail(format!("create write failed: {err}")))?;

        prop_assert!(cloned.is_authorized(&pkey_id(&alice), &group_str));
        prop_assert!(cloned.is_authorized(&pkey_id(&bob), &group_str));
        prop_assert!(!cloned.is_authorized(&pkey_id(&carol), &group_str));
        prop_assert_eq!(cloned.roster_len(&group_str), Some(2));
        let frontier_debug = format!("{:?}", frontier);
        prop_assert!(!frontier_debug.is_empty());
    }
}
