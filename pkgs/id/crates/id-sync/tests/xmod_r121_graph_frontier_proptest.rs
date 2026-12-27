//! Property-based tests for `id_sync::graph_frontier` (Run 121 audit).
//!
//! Covers fail-closed identifier parsing (`is_authorized` and `roster_len`),
//! resolved roster authorization for initial and added members only, and live
//! revocation visibility across cloned `GraphFrontier` handles backed by a
//! shared `SharedEventStore`.

use std::fmt::Write as _;

use id_core::membership::AuthId;
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;
use proptest::prelude::*;

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn pkey_id(key: &p2panda_core::SigningKey) -> String {
    to_hex(key.verifying_key().as_bytes())
}

fn individual(key: &p2panda_core::SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(*key.verifying_key().as_bytes()))
}

fn build_group_op(
    key: &p2panda_core::SigningKey,
    seq: p2panda_core::SeqNum,
    backlink: Option<Hash>,
    after: Vec<Hash>,
    group: Option<Hash>,
    action: &GroupAction<AuthId, ()>,
) -> Option<(Event, Vec<u8>)> {
    let body = id_core::membership::body::encode_body(action).ok()?;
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
    let event = sign(key, seq, backlink, Some(&body), ext).ok()?;
    Some((event, body))
}

fn open_store_with_group(
    alice: &p2panda_core::SigningKey,
    bob: &p2panda_core::SigningKey,
) -> Option<(tempfile::TempDir, EventStore, Hash)> {
    let dir = tempfile::tempdir().ok()?;
    let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).ok()?;
    let create = GroupAction::Create {
        initial_members: vec![
            (individual(alice), Access::manage()),
            (individual(bob), Access::read()),
        ],
    };
    let (ev, body) = build_group_op(alice, 0, None, Vec::new(), None, &create)?;
    let group = ev.id;
    store.ingest_with_body(&ev.bytes, Some(&body), 0).ok()?;
    Some((dir, store, group))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Malformed `origin` or `group` strings always fail closed:
    /// `is_authorized` returns `false` and `roster_len` returns `None` for
    /// unparseable group hashes.
    #[test]
    fn fail_closed_on_malformed_origin_or_group_identifiers(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        bad_origin in "[g-zG-Z !@#]{0,70}",
        bad_group in "[g-zG-Z !@#]{0,70}",
    ) {
        prop_assume!(alice_seed != bob_seed);
        let alice = p2panda_core::SigningKey::from_bytes(&alice_seed);
        let bob = p2panda_core::SigningKey::from_bytes(&bob_seed);
        let Some((_dir, store, group)) = open_store_with_group(&alice, &bob) else {
            prop_assert!(false, "group store setup must succeed");
            return Ok(());
        };
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let valid_group = group.to_string();
        let valid_origin = pkey_id(&alice);

        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
    }

    /// `GraphFrontier` authorizes initial and added members (including when
    /// `group` has surrounding whitespace), refuses outsiders and unknown
    /// group hashes, and reports exact `roster_len`.
    #[test]
    fn resolved_roster_authorizes_initial_and_added_members_only(
        a_byte in 1u8..=60,
        b_byte in 61u8..=120,
        c_byte in 121u8..=180,
        d_byte in 181u8..=240,
        unknown_tag in "[a-z0-9]{1,16}",
    ) {
        let alice = p2panda_core::SigningKey::from_bytes(&[a_byte; 32]);
        let bob = p2panda_core::SigningKey::from_bytes(&[b_byte; 32]);
        let carol = p2panda_core::SigningKey::from_bytes(&[c_byte; 32]);
        let dave = p2panda_core::SigningKey::from_bytes(&[d_byte; 32]);

        let Some((_dir, mut store, group)) = open_store_with_group(&alice, &bob) else {
            prop_assert!(false, "group store setup must succeed");
            return Ok(());
        };
        let add_carol = GroupAction::Add {
            member: individual(&carol),
            access: Access::read(),
        };
        let Some((add_ev, add_body)) = build_group_op(
            &alice,
            1,
            Some(group),
            vec![group],
            Some(group),
            &add_carol,
        ) else {
            prop_assert!(false, "add_carol op must build");
            return Ok(());
        };
        if store.ingest_with_body(&add_ev.bytes, Some(&add_body), 0).is_err() {
            prop_assert!(false, "ingest add_carol must succeed");
            return Ok(());
        }

        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let group_text = group.to_string();
        let padded_group = format!("  {group_text}\n");

        prop_assert!(frontier.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(frontier.is_authorized(&pkey_id(&bob), &padded_group));
        prop_assert!(frontier.is_authorized(&pkey_id(&carol), &group_text));
        prop_assert!(!frontier.is_authorized(&pkey_id(&dave), &group_text));
        prop_assert_eq!(frontier.roster_len(&group_text), Some(3));

        let unknown_group = Hash::digest(unknown_tag.as_bytes()).to_string();
        if unknown_group != group_text {
            prop_assert!(!frontier.is_authorized(&pkey_id(&alice), &unknown_group));
        }
    }

    /// Cloned `GraphFrontier` instances share the same `SharedEventStore`:
    /// ingesting a `GroupAction::Remove` immediately revokes the removed
    /// member across all clones and decrements `roster_len`.
    #[test]
    fn member_removal_revokes_authorization_across_cloned_frontiers(
        a_byte in 1u8..=120,
        b_byte in 121u8..=240,
    ) {
        let alice = p2panda_core::SigningKey::from_bytes(&[a_byte; 32]);
        let bob = p2panda_core::SigningKey::from_bytes(&[b_byte; 32]);

        let Some((_dir, store, group)) = open_store_with_group(&alice, &bob) else {
            prop_assert!(false, "group store setup must succeed");
            return Ok(());
        };
        let shared = SharedEventStore::new(store);
        let frontier_a = GraphFrontier::new(shared.clone());
        let frontier_b = frontier_a.clone();
        let group_text = group.to_string();

        prop_assert!(frontier_a.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert!(frontier_b.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert_eq!(frontier_a.roster_len(&group_text), Some(2));

        let remove_bob = GroupAction::Remove {
            member: individual(&bob),
        };
        let Some((rem_ev, rem_body)) = build_group_op(
            &alice,
            1,
            Some(group),
            vec![group],
            Some(group),
            &remove_bob,
        ) else {
            prop_assert!(false, "remove_bob op must build");
            return Ok(());
        };
        if shared.ingest(&rem_ev.bytes, Some(&rem_body), 0).is_err() {
            prop_assert!(false, "ingest remove_bob must succeed");
            return Ok(());
        }

        prop_assert!(frontier_a.is_authorized(&pkey_id(&alice), &group_text));
        prop_assert!(!frontier_a.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert!(!frontier_b.is_authorized(&pkey_id(&bob), &group_text));
        prop_assert_eq!(frontier_b.roster_len(&group_text), Some(1));
    }
}
