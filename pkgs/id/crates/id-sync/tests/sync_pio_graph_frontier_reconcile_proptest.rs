//! Cross-module property-based tests for `pio` (Private Interest Overlap +
//! RBSR set reconciliation) and `graph_frontier` (signed-graph
//! `MembershipFrontier` over `EventStore`) (`Refs #21531`, `Refs #3796`,
//! `Refs #13043`, `Refs #4406`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::membership::AuthId;
use id_core::waiting::{AuthorKey, WaitingLimits};
use id_events::event_store::EventStore;
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use id_sync::relay_gate::MembershipFrontier;
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hex_encode_32(bytes: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn pkey(seed: u8) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&[seed; 32])
}

fn author_of(key: &p2panda_core::SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

fn individual(key: &p2panda_core::SigningKey) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(author_of(key)))
}

fn signed_group_op(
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn pio_bind_hash_domain_separation_and_overlap_symmetry(
        ns_prefix in "[a-z]{1,8}",
        split_char in "[a-z]{1,4}",
        topic_suffix in "[a-z]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
        epoch in 0u64..10_000u64,
    ) {
        // Length-prefixing prevents concatenation ambiguity: (ns + split, topic) != (ns, split + topic).
        let cap_hash_a = read_cap_hash(&cap_a);
        let i1 = Interest {
            namespace: format!("{ns_prefix}{split_char}"),
            topic: topic_suffix.clone(),
        };
        let i2 = Interest {
            namespace: ns_prefix,
            topic: format!("{split_char}{topic_suffix}"),
        };
        prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i2, &cap_hash_a));

        // Overlap is symmetric, sorted, deduplicated, and epoch-scoped.
        let cap_hash_b = read_cap_hash(&cap_b);
        let my_interests = vec![(i1.clone(), cap_hash_a), (i2.clone(), cap_hash_b)];
        let their_interests = vec![(i1.clone(), cap_hash_a), (i1.clone(), cap_hash_a)];
        let their_ann: Vec<PioAnnouncement> = their_interests
            .iter()
            .map(|(int, ch)| PioAnnouncement::new(int, ch, epoch))
            .collect();
        let my_ann: Vec<PioAnnouncement> = my_interests
            .iter()
            .map(|(int, ch)| PioAnnouncement::new(int, ch, epoch))
            .collect();

        let ov_ab = overlap(&my_interests, &their_ann, epoch);
        let ov_ba = overlap(&their_interests, &my_ann, epoch);
        prop_assert_eq!(&ov_ab, &ov_ba);
        prop_assert!(ov_ab.contains(&bind_hash(&i1, &cap_hash_a)));
        // Strict ascending order (sorted and deduplicated).
        for win in ov_ab.windows(2) {
            prop_assert!(win[0] < win[1]);
        }

        // Different epoch yields zero overlap.
        let other_epoch = epoch.wrapping_add(1);
        prop_assert!(overlap(&my_interests, &their_ann, other_epoch).is_empty());
    }

    #[test]
    fn pio_reconcile_computes_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..32),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..32),
        leaf_size in 1u64..=8u64,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        let rec = reconcile(&local, &remote, leaf_size);
        prop_assert_eq!(&rec.only_local, &expected_only_local);
        prop_assert_eq!(&rec.only_remote, &expected_only_remote);
        prop_assert!(rec.rounds >= 1);
        if local == remote {
            prop_assert_eq!(rec.rounds, 1);
        }

        // Swapping local and remote swaps only_local and only_remote identically.
        let swapped = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(swapped.only_local, rec.only_remote);
        prop_assert_eq!(swapped.only_remote, rec.only_local);
    }

    #[test]
    fn graph_frontier_fails_closed_on_malformed_inputs(
        origin in ".*",
        group in ".*",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        prop_assert!(!frontier.is_authorized(&origin, &group));
    }

    #[test]
    fn graph_frontier_tracks_create_and_remove_live(
        admin_seed in 1u8..=80u8,
        member_offset in 1u8..=80u8,
        stranger_offset in 1u8..=80u8,
    ) {
        let member_seed = admin_seed.wrapping_add(member_offset);
        let stranger_seed = member_seed.wrapping_add(stranger_offset);
        prop_assume!(admin_seed != member_seed && admin_seed != stranger_seed && member_seed != stranger_seed);

        let admin = pkey(admin_seed);
        let member = pkey(member_seed);
        let stranger = pkey(stranger_seed);

        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();

        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&admin), Access::manage()),
                (individual(&member), Access::read()),
            ],
        };
        let (create_ev, create_body) = signed_group_op(&admin, 0, None, vec![], None, &create);
        let group_id = create_ev.id;
        store
            .ingest_with_body(&create_ev.bytes, Some(&create_body), 0)
            .unwrap();
        prop_assert!(store.event_applied(&group_id).unwrap());

        let shared = SharedEventStore::new(store);
        let frontier = GraphFrontier::new(shared.clone());

        let admin_hex = hex_encode_32(&author_of(&admin));
        let member_hex = hex_encode_32(&author_of(&member));
        let stranger_hex = hex_encode_32(&author_of(&stranger));
        let group_text = group_id.to_string();

        prop_assert!(frontier.is_authorized(&admin_hex, &group_text));
        prop_assert!(frontier.is_authorized(&member_hex, &group_text));
        prop_assert!(!frontier.is_authorized(&stranger_hex, &group_text));

        // Removing member immediately invalidates cached roster authorization on the shared frontier.
        let remove = GroupAction::Remove {
            member: individual(&member),
        };
        let (rm_ev, rm_body) = signed_group_op(
            &admin,
            1,
            Some(group_id),
            vec![group_id],
            Some(group_id),
            &remove,
        );
        shared
            .write(|s| Ok(s.ingest_with_body(&rm_ev.bytes, Some(&rm_body), 0)?))
            .unwrap();

        prop_assert!(frontier.is_authorized(&admin_hex, &group_text));
        prop_assert!(!frontier.is_authorized(&member_hex, &group_text));
        prop_assert!(!frontier.is_authorized(&stranger_hex, &group_text));
    }
}
