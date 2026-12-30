//! Defensive offline-replay verification suite for `id_sync::graph_frontier` (Refs #3796).
//!
//! Validates graph-backed `MembershipFrontier` authorization: fail-closed
//! rejection of malformed or unknown origin/group identifiers, resolved roster
//! membership across create/add/remove operations, live visibility through
//! cloned `GraphFrontier` handles, whitespace normalization rules, and memoized
//! roster cache diagnostics.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hex::hex_encode;
use id_core::membership::AuthId;
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::{Hash, SeqNum, SigningKey};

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

fn open_store_with_group(
    alice: &SigningKey,
    bob: &SigningKey,
) -> (tempfile::TempDir, EventStore, Hash) {
    let dir = tempfile::tempdir().unwrap();
    let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
    let create = GroupAction::Create {
        initial_members: vec![
            (individual(alice), Access::manage()),
            (individual(bob), Access::read()),
        ],
    };
    let (event, body) = group_op(alice, 0, None, vec![], None, &create);
    let group = event.id;
    store
        .ingest_with_body(&event.bytes, Some(&body), 0)
        .unwrap();
    assert!(store.event_applied(&group).unwrap());
    (dir, store, group)
}

#[test]
fn malformed_origin_and_group_identifiers_fail_closed() {
    let (alice, bob) = (pkey(11), pkey(12));
    let (_dir, store, group) = open_store_with_group(&alice, &bob);
    let frontier = GraphFrontier::new(SharedEventStore::new(store));
    let valid_group = group.to_string();
    let valid_origin = pkey_id(&alice);

    for bad_origin in ["", "not-hex", "abcd", &"aa".repeat(31), &"aa".repeat(33)] {
        assert!(!frontier.is_authorized(bad_origin, &valid_group));
    }
    for bad_group in ["", "not-a-hash", "00", "zzzz"] {
        assert!(!frontier.is_authorized(&valid_origin, bad_group));
        assert_eq!(frontier.roster_len(bad_group), None);
    }

    let unknown_group = Hash::digest(b"nonexistent-group").to_string();
    assert!(!frontier.is_authorized(&valid_origin, &unknown_group));
}

#[test]
fn resolved_roster_authorizes_initial_and_added_members_and_refuses_strangers() {
    let (alice, bob, carol, dave) = (pkey(21), pkey(22), pkey(23), pkey(24));
    let (_dir, mut store, group) = open_store_with_group(&alice, &bob);

    let add_carol = GroupAction::Add {
        member: individual(&carol),
        access: Access::read(),
    };
    let (ev, body) = group_op(&alice, 1, Some(group), vec![group], Some(group), &add_carol);
    store.ingest_with_body(&ev.bytes, Some(&body), 0).unwrap();
    assert!(store.event_applied(&ev.id).unwrap());

    let frontier = GraphFrontier::new(SharedEventStore::new(store));
    let group_str = group.to_string();

    assert_eq!(frontier.roster_len(&group_str), Some(3));
    assert!(frontier.is_authorized(&pkey_id(&alice), &group_str));
    assert!(frontier.is_authorized(&pkey_id(&bob), &group_str));
    assert!(frontier.is_authorized(&pkey_id(&carol), &group_str));
    assert!(!frontier.is_authorized(&pkey_id(&dave), &group_str));
}

#[test]
fn removed_member_is_immediately_revoked_at_frontier() {
    let (alice, bob) = (pkey(31), pkey(32));
    let (_dir, mut store, group) = open_store_with_group(&alice, &bob);

    let remove_bob = GroupAction::Remove {
        member: individual(&bob),
    };
    let (ev, body) = group_op(
        &alice,
        1,
        Some(group),
        vec![group],
        Some(group),
        &remove_bob,
    );
    store.ingest_with_body(&ev.bytes, Some(&body), 0).unwrap();
    assert!(store.event_applied(&ev.id).unwrap());

    let frontier = GraphFrontier::new(SharedEventStore::new(store));
    let group_str = group.to_string();

    assert_eq!(frontier.roster_len(&group_str), Some(1));
    assert!(frontier.is_authorized(&pkey_id(&alice), &group_str));
    assert!(!frontier.is_authorized(&pkey_id(&bob), &group_str));
}

#[test]
fn cloned_frontier_observes_live_membership_ingests_via_shared_store() {
    let (alice, bob, carol) = (pkey(41), pkey(42), pkey(43));
    let (_dir, store, group) = open_store_with_group(&alice, &bob);
    let frontier = GraphFrontier::new(SharedEventStore::new(store));
    let clone = frontier.clone();
    let group_str = group.to_string();

    assert!(!clone.is_authorized(&pkey_id(&carol), &group_str));

    let add_carol = GroupAction::Add {
        member: individual(&carol),
        access: Access::read(),
    };
    let (add_ev, add_body) = group_op(&alice, 1, Some(group), vec![group], Some(group), &add_carol);
    frontier
        .store()
        .write(|s| {
            s.ingest_with_body(&add_ev.bytes, Some(&add_body), 0)?;
            Ok(())
        })
        .unwrap();

    assert!(clone.is_authorized(&pkey_id(&carol), &group_str));
    assert_eq!(clone.roster_len(&group_str), Some(3));
}

#[test]
fn group_hash_trims_whitespace_while_padded_origin_fails_closed() {
    let (alice, bob) = (pkey(51), pkey(52));
    let (_dir, store, group) = open_store_with_group(&alice, &bob);
    let frontier = GraphFrontier::new(SharedEventStore::new(store));

    let padded_group = format!("  {group}\n");
    let valid_origin = pkey_id(&alice);
    let padded_origin = format!(" {valid_origin} ");

    assert!(frontier.is_authorized(&valid_origin, &padded_group));
    assert_eq!(frontier.roster_len(&padded_group), Some(2));
    assert!(!frontier.is_authorized(&padded_origin, &group.to_string()));
}

#[test]
fn roster_cache_diagnostics_populate_on_lookup() {
    let (alice, bob) = (pkey(61), pkey(62));
    let (_dir, store, group) = open_store_with_group(&alice, &bob);
    let frontier = GraphFrontier::new(SharedEventStore::new(store));

    assert_eq!(frontier.roster_cache_entries(), 0);
    assert_eq!(frontier.roster_cache_payload_bytes(), 0);

    assert!(frontier.is_authorized(&pkey_id(&alice), &group.to_string()));
    assert!(frontier.roster_cache_entries() >= 1);
}
