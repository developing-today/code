//! Property-based audit tests for `id_sync::graph_frontier` (#3796, #13043, #5534).
//!
//! Covers:
//! 1. Fail-closed rejection of malformed origins and group hashes across `is_authorized` and `roster_len`.
//! 2. Live roster tracking across `Create`, `Add`, and `Remove` operations ingested through `SharedEventStore`.
//! 3. Whitespace trimming parity on `group` identifiers and clone-shared live state.
//! 4. Unknown-group authorization refusal and bounded roster cache invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
use p2panda_core::{Hash, SeqNum, SigningKey};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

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

fn open_frontier() -> (
    tempfile::TempDir,
    SharedEventStore<EventStore>,
    GraphFrontier,
) {
    let dir = tempfile::tempdir().unwrap();
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
    let shared = SharedEventStore::new(store);
    let frontier = GraphFrontier::new(shared.clone());
    (dir, shared, frontier)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn malformed_origin_or_group_always_fails_closed(
        bad_origin in "[^0-9a-fA-F]{1,20}|[0-9a-f]{1,63}|[0-9a-f]{65,80}",
        bad_group in "[^0-9a-fA-F]{1,20}|[0-9a-f]{1,63}",
        seed in 1u8..=250u8,
    ) {
        let (_dir, _shared, frontier) = open_frontier();
        let valid_origin = pkey_id(&pkey(seed));
        let valid_group = Hash::digest([seed; 4]).to_string();

        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
        prop_assert_eq!(frontier.roster_len(&valid_group), Some(0));
    }

    #[test]
    fn roster_membership_tracks_create_add_and_remove_live(
        base_seed in 1u8..=240u8,
    ) {
        let alice = pkey(base_seed);
        let bob = pkey(base_seed + 1);
        let carol = pkey(base_seed + 2);
        let stranger = pkey(base_seed + 3);

        let (_dir, shared, frontier) = open_frontier();
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_event.id;
        let group_text = group.to_string();

        shared
            .ingest(&create_event.bytes, Some(&create_body), 0)
            .unwrap();

        prop_assert_eq!(frontier.roster_len(&group_text), Some(2));
        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(frontier.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&carol), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&stranger), &group_text));

        // Add Carol through the shared store: frontier sees Carol immediately.
        let add_carol = GroupAction::Add {
            member: individual(&carol),
            access: Access::read(),
        };
        let (add_event, add_body) =
            group_op(&alice, 1, Some(group), vec![group], Some(group), &add_carol);
        shared.ingest(&add_event.bytes, Some(&add_body), 0).unwrap();

        prop_assert_eq!(frontier.roster_len(&group_text), Some(3));
        prop_assert!(frontier.is_authorized(&pkey_id(&carol), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&stranger), &group_text));

        // Remove Bob through the shared store: Bob is refused immediately.
        let remove_bob = GroupAction::Remove {
            member: individual(&bob),
        };
        let (remove_event, remove_body) = group_op(
            &alice,
            2,
            Some(add_event.id),
            vec![add_event.id],
            Some(group),
            &remove_bob,
        );
        shared
            .ingest(&remove_event.bytes, Some(&remove_body), 0)
            .unwrap();

        prop_assert_eq!(frontier.roster_len(&group_text), Some(2));
        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert!(frontier.is_authorized(&pkey_id(&carol), &group_text));
    }

    #[test]
    fn roster_len_trims_whitespace_and_clones_share_live_state(
        base_seed in 1u8..=240u8,
        pad_left in "[ \t]{0,3}",
        pad_right in "[ \t]{0,3}",
    ) {
        let alice = pkey(base_seed);
        let bob = pkey(base_seed + 1);

        let (_dir, shared, frontier) = open_frontier();
        let cloned = frontier.clone();

        let create = GroupAction::Create {
            initial_members: vec![(individual(&alice), Access::manage())],
        };
        let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_event.id;
        let group_text = group.to_string();
        let padded = format!("{pad_left}{group_text}{pad_right}");

        shared
            .ingest(&create_event.bytes, Some(&create_body), 0)
            .unwrap();

        prop_assert_eq!(frontier.roster_len(&padded), Some(1));
        prop_assert_eq!(cloned.roster_len(&group_text), Some(1));
        prop_assert!(cloned.is_authorized(&pkey_id(&alice), &padded));
        prop_assert!(!cloned.is_authorized(&pkey_id(&bob), &padded));
    }

    #[test]
    fn unknown_group_queries_never_authorize_and_respect_cache_bounds(
        origin_seed in 1u8..=250u8,
        probes in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=24), 1..=8),
    ) {
        let (_dir, _shared, frontier) = open_frontier();
        let origin = pkey_id(&pkey(origin_seed));

        for payload in &probes {
            let group = Hash::digest(payload).to_string();
            prop_assert!(!frontier.is_authorized(&origin, &group));
            prop_assert_eq!(frontier.roster_len(&group), Some(0));
        }

        prop_assert!(frontier.roster_cache_entries() <= MAX_ROSTER_CACHE_ENTRIES);
        prop_assert!(frontier.roster_cache_payload_bytes() <= MAX_ROSTER_CACHE_PAYLOAD_BYTES);
    }
}
