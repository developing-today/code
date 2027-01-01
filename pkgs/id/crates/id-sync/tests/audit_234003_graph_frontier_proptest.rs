#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;
use std::str::FromStr;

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

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn pkey(seed: [u8; 32]) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&seed)
}

fn pkey_id(key: &p2panda_core::SigningKey) -> String {
    hex_encode(key.verifying_key().as_bytes())
}

fn individual(key: &p2panda_core::SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(*key.verifying_key().as_bytes()))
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

proptest! {
    #[test]
    fn malformed_origin_or_group_always_fails_closed(
        bad_origin in "[g-zG-Z !@#$%^&*()-]{0,40}",
        bad_group in "[g-zG-Z !@#$%^&*()-]{0,40}",
        valid_origin_bytes in any::<[u8; 32]>(),
        valid_group_seed in any::<[u8; 16]>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        let valid_origin = hex_encode(&valid_origin_bytes);
        let valid_group = Hash::digest(&valid_group_seed).to_string();

        if bad_origin.len() != 64 || !bad_origin.bytes().all(|b| b.is_ascii_hexdigit()) {
            prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        }
        if Hash::from_str(bad_group.trim()).is_err() {
            prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
            prop_assert_eq!(frontier.roster_len(&bad_group), None);
        }
    }

    #[test]
    fn unknown_valid_group_hashes_have_empty_roster_and_authorize_nobody(
        origin_bytes in any::<[u8; 32]>(),
        group_seed in any::<[u8; 16]>(),
        pad_spaces in 0_usize..=4,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        let origin = hex_encode(&origin_bytes);
        let group = Hash::digest(&group_seed).to_string();
        let padded = format!("{}{group}{}", " ".repeat(pad_spaces), " ".repeat(pad_spaces));

        prop_assert!(!frontier.is_authorized(&origin, &group));
        prop_assert!(!frontier.is_authorized(&origin, &padded));
        prop_assert_eq!(frontier.roster_len(&group), Some(0));
        prop_assert_eq!(frontier.roster_len(&padded), Some(0));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn group_membership_create_add_and_remove_reflected_immediately(
        s_alice in any::<[u8; 32]>(),
        s_bob in any::<[u8; 32]>(),
        s_carol in any::<[u8; 32]>(),
        s_stranger in any::<[u8; 32]>(),
    ) {
        let alice = pkey(s_alice);
        let bob = pkey(s_bob);
        let carol = pkey(s_carol);
        let stranger = pkey(s_stranger);

        let a_id = pkey_id(&alice);
        let b_id = pkey_id(&bob);
        let c_id = pkey_id(&carol);
        let x_id = pkey_id(&stranger);
        prop_assume!(a_id != b_id && a_id != c_id && a_id != x_id && b_id != c_id && b_id != x_id && c_id != x_id);

        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let shared = SharedEventStore::new(store);
        let frontier = GraphFrontier::new(shared.clone());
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

        prop_assert!(frontier.is_authorized(&a_id, &group_text));
        prop_assert!(frontier.is_authorized(&b_id, &group_text));
        prop_assert!(!frontier.is_authorized(&c_id, &group_text));
        prop_assert!(!frontier.is_authorized(&x_id, &group_text));
        prop_assert_eq!(frontier.roster_len(&group_text), Some(2));
        prop_assert_eq!(cloned.roster_len(&format!("  {group_text}  ")), Some(2));

        // Add Carol through the shared store: both clones observe immediately.
        let add_carol = GroupAction::Add {
            member: individual(&carol),
            access: Access::read(),
        };
        let (add_ev, add_body) = group_op(&alice, 1, Some(group), vec![group], Some(group), &add_carol);
        shared.ingest(&add_ev.bytes, Some(&add_body), 0).unwrap();

        prop_assert!(cloned.is_authorized(&c_id, &group_text));
        prop_assert_eq!(frontier.roster_len(&group_text), Some(3));

        // Remove Bob through the shared store: Bob is refused immediately.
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

        prop_assert!(frontier.is_authorized(&a_id, &group_text));
        prop_assert!(!frontier.is_authorized(&b_id, &group_text));
        prop_assert!(frontier.is_authorized(&c_id, &group_text));
        prop_assert!(!frontier.is_authorized(&x_id, &group_text));
        prop_assert_eq!(cloned.roster_len(&group_text), Some(2));
        prop_assert!(frontier.roster_cache_entries() >= 1);
        prop_assert!(frontier.roster_cache_payload_bytes() > 0);
    }
}
