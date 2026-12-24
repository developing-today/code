//! Property-based tests for `id_sync::graph_frontier::GraphFrontier`.
//!
//! Covers fail-closed behavior on malformed origins, malformed group hashes,
//! and unknown groups, as well as immediate authorization reflection across
//! signed group creation and member removal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;

use id_core::membership::AuthId;
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier as _;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn pkey(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pkey_hex(key: &SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn individual(key: &SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(*key.verifying_key().as_bytes()))
}

fn group_op(
    key: &SigningKey,
    seq: u64,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> (id_store::chain::Event, Vec<u8>) {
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
    let event = sign(key, seq.try_into().unwrap(), backlink, Some(&body), ext).unwrap();
    (event, body)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_fail_closed_on_malformed_or_unknown_identifiers(
        bad_origin in "[^a-fA-F0-9]{1,32}|[a-f0-9]{1,63}",
        bad_group in "[^a-fA-F0-9]{1,32}|[a-f0-9]{1,63}",
        origin_bytes in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        // Malformed origin and/or group must always fail closed.
        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));

        let valid_origin = hex_encode(&origin_bytes);
        let valid_group = hex_encode(&group_bytes);
        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));

        // Well-formed but unknown group must also fail closed.
        prop_assert!(!frontier.is_authorized(&valid_origin, &valid_group));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_signed_group_create_and_remove_updates_frontier_immediately(
        alice_seed in 1u8..=80,
        bob_seed in 81u8..=160,
        carol_seed in 161u8..=240,
    ) {
        let alice = pkey(alice_seed);
        let bob = pkey(bob_seed);
        let carol = pkey(carol_seed);

        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();

        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_ev, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group_id = create_ev.id;
        store
            .ingest_with_body(&create_ev.bytes, Some(&create_body), 0)
            .unwrap();

        let shared = SharedEventStore::new(store);
        let frontier = GraphFrontier::new(shared.clone());
        let group_str = group_id.to_string();
        let padded_group = format!("  {group_str}  ");

        prop_assert!(frontier.is_authorized(&pkey_hex(&alice), &group_str));
        prop_assert!(frontier.is_authorized(&pkey_hex(&bob), &padded_group));
        prop_assert!(!frontier.is_authorized(&pkey_hex(&carol), &group_str));

        // Removing Bob through the shared store takes effect immediately on the frontier.
        let remove = GroupAction::Remove {
            member: individual(&bob),
        };
        let (rem_ev, rem_body) = group_op(
            &alice,
            1,
            Some(group_id),
            vec![group_id],
            Some(group_id),
            &remove,
        );
        shared
            .ingest(&rem_ev.bytes, Some(&rem_body), 0)
            .unwrap();

        prop_assert!(frontier.is_authorized(&pkey_hex(&alice), &group_str));
        prop_assert!(!frontier.is_authorized(&pkey_hex(&bob), &group_str));
        prop_assert!(!frontier.is_authorized(&pkey_hex(&carol), &group_str));
    }
}
