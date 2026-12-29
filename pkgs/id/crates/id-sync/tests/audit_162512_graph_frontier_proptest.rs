//! Property-based tests for `id_sync::graph_frontier` (Run 156, Refs #3796).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn hex_encode_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn pkey(seed: [u8; 32]) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&seed)
}

fn pkey_hex(key: &p2panda_core::SigningKey) -> String {
    hex_encode_lower(key.verifying_key().as_bytes())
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
    fn prop_malformed_origin_or_group_fails_closed(
        bad_origin in "[g-zG-Z !@#]{0,20}",
        bad_group in "[g-zG-Z !@#]{0,20}",
        valid_origin_bytes in any::<[u8; 32]>(),
        valid_group_seed in any::<[u8; 16]>(),
    ) {
        let (_dir, _shared, frontier) = open_frontier();
        let valid_origin = hex_encode_lower(&valid_origin_bytes);
        let valid_group = Hash::digest(valid_group_seed).to_string();

        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
    }

    #[test]
    fn prop_unknown_valid_hash_group_authorizes_nobody_and_has_zero_roster(
        origin_bytes in any::<[u8; 32]>(),
        group_seed in any::<[u8; 16]>(),
        pad_spaces in 0usize..3usize,
    ) {
        let (_dir, _shared, frontier) = open_frontier();
        let origin = hex_encode_lower(&origin_bytes);
        let pad = " ".repeat(pad_spaces);
        let group = format!("{pad}{}{pad}", Hash::digest(group_seed));

        prop_assert!(!frontier.is_authorized(&origin, &group));
        prop_assert_eq!(frontier.roster_len(&group), Some(0));
    }

    #[test]
    fn prop_group_create_authorizes_initial_members_only_and_reports_roster_len(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        uppercase_origin in any::<bool>(),
    ) {
        prop_assume!(seed_a != seed_b && seed_a != seed_c && seed_b != seed_c);
        let (alice, bob, stranger) = (pkey(seed_a), pkey(seed_b), pkey(seed_c));
        let (_dir, shared, frontier) = open_frontier();

        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (ev, body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = ev.id;
        shared.ingest(&ev.bytes, Some(&body), 0).unwrap();

        let group_text = format!("  {group}  ");
        let fmt_key = |k: &p2panda_core::SigningKey| {
            let h = pkey_hex(k);
            if uppercase_origin {
                h.to_ascii_uppercase()
            } else {
                h
            }
        };

        prop_assert!(frontier.is_authorized(&fmt_key(&alice), &group_text));
        prop_assert!(frontier.is_authorized(&fmt_key(&bob), &group_text));
        prop_assert!(!frontier.is_authorized(&fmt_key(&stranger), &group_text));
        prop_assert_eq!(frontier.roster_len(&group_text), Some(2));
        prop_assert!(frontier.roster_cache_entries() >= 1);
        prop_assert!(frontier.roster_cache_payload_bytes() > 0);
    }

    #[test]
    fn prop_add_then_remove_through_shared_store_updates_cloned_frontier(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
    ) {
        prop_assume!(seed_a != seed_b && seed_a != seed_c && seed_b != seed_c);
        let (alice, bob, carol) = (pkey(seed_a), pkey(seed_b), pkey(seed_c));
        let (_dir, shared, frontier) = open_frontier();
        let cloned = frontier.clone();

        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), Access::manage()),
                (individual(&bob), Access::read()),
            ],
        };
        let (create_ev, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_ev.id;
        let group_text = group.to_string();
        shared.ingest(&create_ev.bytes, Some(&create_body), 0).unwrap();
        prop_assert!(cloned.is_authorized(&pkey_hex(&bob), &group_text));
        prop_assert!(!cloned.is_authorized(&pkey_hex(&carol), &group_text));

        let add_carol = GroupAction::Add {
            member: individual(&carol),
            access: Access::read(),
        };
        let (add_ev, add_body) =
            group_op(&alice, 1, Some(group), vec![group], Some(group), &add_carol);
        shared.ingest(&add_ev.bytes, Some(&add_body), 0).unwrap();
        prop_assert!(cloned.is_authorized(&pkey_hex(&carol), &group_text));
        prop_assert_eq!(cloned.roster_len(&group_text), Some(3));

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
        shared.ingest(&rem_ev.bytes, Some(&rem_body), 0).unwrap();

        prop_assert!(cloned.is_authorized(&pkey_hex(&alice), &group_text));
        prop_assert!(cloned.is_authorized(&pkey_hex(&carol), &group_text));
        prop_assert!(!cloned.is_authorized(&pkey_hex(&bob), &group_text));
        prop_assert_eq!(cloned.roster_len(&group_text), Some(2));
        prop_assert_eq!(
            cloned.roster_cache_entries(),
            cloned
                .store()
                .read(|s| Ok(s.roster_cache_entries()))
                .unwrap()
        );
    }
}
