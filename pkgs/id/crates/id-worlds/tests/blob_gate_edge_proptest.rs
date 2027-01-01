//! Edge-case property-based tests for `id_worlds::blob_gate` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use id_events::world_access::WorldAccess;
use id_groups::blob_gate::{BlobPolicy, Request, decide};
use id_worlds::blob_gate::{
    FoldedWorlds, RefreshingWorlds, build_reference_index, fold_group_events, hashseq_children,
    world_key,
};
use id_worlds::groups::policy::Policy;
use id_worlds::groups::worlds::Worlds;
use id_worlds::groups::{Body, Create, Event, MemberOp, RemoveMode, Role, Template};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;
use p2panda_core::Hash as PandaHash;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn endpoint(byte: u8) -> EndpointId {
    SecretKey::from_bytes(&[byte; 32]).public()
}

fn blob_hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn role_strategy() -> impl Strategy<Value = Role> {
    prop_oneof![
        Just(Role::Pull),
        Just(Role::Read),
        Just(Role::Write),
        Just(Role::Admin),
    ]
}

fn create_body() -> Body {
    Body::Create(Create {
        template: Template::Custom,
        policy: Policy::default(),
        members: Vec::new(),
        admins_on_create: false,
    })
}

proptest! {
    #[test]
    fn hashseq_children_chunking_and_ragged_rejection(
        bytes in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let children = hashseq_children(&bytes);
        if bytes.is_empty() || !bytes.len().is_multiple_of(32) {
            prop_assert!(children.is_empty());
        } else {
            prop_assert_eq!(children.len(), bytes.len() / 32);
            let mut joined = Vec::with_capacity(bytes.len());
            for child in children {
                joined.extend_from_slice(child.as_bytes());
            }
            prop_assert_eq!(joined, bytes);
        }
    }

    #[test]
    fn build_reference_index_transitive_fixpoint_and_isolation(
        seeds in prop::collection::vec((0_u8..10_u8, 0_u8..4_u8), 0..=16),
        edges in prop::collection::vec((0_u8..10_u8, 0_u8..10_u8), 0..=20),
    ) {
        let mut adj: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for &(u, v) in &edges {
            adj.entry(blob_hash(u)).or_default().push(blob_hash(v));
        }
        let seed_pairs: Vec<(Hash, String)> = seeds
            .iter()
            .map(|&(h, w)| (blob_hash(h), format!("w-{w}")))
            .collect();

        let index = build_reference_index(seed_pairs.clone(), |h| {
            adj.get(h).cloned().unwrap_or_default()
        });

        for (h, w) in &seed_pairs {
            prop_assert!(index.get(h).is_some_and(|worlds| worlds.contains(w)));
        }
        for &(u, v) in &edges {
            if let Some(u_worlds) = index.get(&blob_hash(u)) {
                let v_worlds = index.get(&blob_hash(v));
                for w in u_worlds {
                    prop_assert!(v_worlds.is_some_and(|set| set.contains(w)));
                }
            }
        }
        prop_assert!(!index.contains_key(&blob_hash(250)));
    }

    #[test]
    fn folded_worlds_per_world_membership_and_role_isolation(
        founder_b in 1_u8..=80,
        member_b in 81_u8..=160,
        stranger_b in 161_u8..=240,
        role in role_strategy(),
        removed in any::<bool>(),
        blob_b in 1_u8..=200,
    ) {
        let founder = endpoint(founder_b);
        let member = endpoint(member_b);
        let stranger = endpoint(stranger_b);
        let create_id = PandaHash::digest(&[founder_b, 1]);
        let add_id = PandaHash::digest(&[member_b, 2]);
        let remove_id = PandaHash::digest(&[member_b, 3]);

        let mut events = vec![
            Event {
                id: create_id,
                author: *founder.as_bytes(),
                after: Vec::new(),
                group: None,
                at: None,
                body: create_body(),
            },
            Event {
                id: add_id,
                author: *founder.as_bytes(),
                after: vec![create_id],
                group: Some(create_id),
                at: None,
                body: Body::Member(MemberOp::Add {
                    member: *member.as_bytes(),
                    role,
                }),
            },
        ];
        if removed {
            events.push(Event {
                id: remove_id,
                author: *founder.as_bytes(),
                after: vec![add_id],
                group: Some(create_id),
                at: None,
                body: Body::Member(MemberOp::Remove {
                    member: *member.as_bytes(),
                    mode: RemoveMode::Revoke,
                }),
            });
        }

        let worlds = Worlds::fold(&BTreeMap::from([("docs".to_owned(), events)]), BTreeMap::new())
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let target_blob = blob_hash(blob_b);
        let unindexed_blob = blob_hash(blob_b.wrapping_add(1));
        let gate = FoldedWorlds::new(
            worlds,
            HashMap::from([(target_blob, BTreeSet::from(["docs".to_owned()]))]),
        );

        prop_assert!(!gate.is_group_projection());
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(gate.is_blob_indexed(&target_blob));
        prop_assert!(!gate.is_blob_indexed(&unindexed_blob));

        let policy = BlobPolicy::default();
        prop_assert!(decide(&gate, &policy, &founder, &target_blob, Request::Fetch));
        prop_assert_eq!(decide(&gate, &policy, &member, &target_blob, Request::Fetch), !removed);
        prop_assert!(!decide(&gate, &policy, &stranger, &target_blob, Request::Fetch));
        prop_assert!(!decide(&gate, &policy, &founder, &unindexed_blob, Request::Fetch));
    }

    #[test]
    fn group_projection_cross_world_isolation_and_invalid_world_key(
        founder_b in 1_u8..=60,
        member_a_b in 61_u8..=120,
        member_b_b in 121_u8..=180,
        bad_world_key in "not-a-hex-key-[a-z0-9]{1,10}",
        allow_observe in any::<bool>(),
    ) {
        let founder = endpoint(founder_b);
        let member_a = endpoint(member_a_b);
        let member_b = endpoint(member_b_b);
        let create_a = PandaHash::digest(&[founder_b, 10]);
        let add_a = PandaHash::digest(&[member_a_b, 11]);
        let create_b = PandaHash::digest(&[founder_b, 12]);
        let add_b = PandaHash::digest(&[member_b_b, 13]);

        let events = vec![
            Event {
                id: create_a,
                author: *founder.as_bytes(),
                after: Vec::new(),
                group: None,
                at: None,
                body: create_body(),
            },
            Event {
                id: add_a,
                author: *founder.as_bytes(),
                after: vec![create_a],
                group: Some(create_a),
                at: None,
                body: Body::Member(MemberOp::Add {
                    member: *member_a.as_bytes(),
                    role: Role::Read,
                }),
            },
            Event {
                id: create_b,
                author: *founder.as_bytes(),
                after: vec![create_a, add_a],
                group: None,
                at: None,
                body: create_body(),
            },
            Event {
                id: add_b,
                author: *founder.as_bytes(),
                after: vec![create_b, add_a],
                group: Some(create_b),
                at: None,
                body: Body::Member(MemberOp::Add {
                    member: *member_b.as_bytes(),
                    role: Role::Pull,
                }),
            },
        ];

        let projection = fold_group_events(&events)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let key_a = world_key(&create_a);
        let key_b = world_key(&create_b);
        let blob_a = blob_hash(41);
        let blob_b = blob_hash(42);
        let index = build_reference_index(
            [(blob_a, key_a.clone()), (blob_b, key_b.clone())],
            |_| Vec::new(),
        );
        let gate = FoldedWorlds::from_group_projection(projection, index);

        prop_assert!(gate.is_group_projection());
        prop_assert!(gate.is_current_member(&key_a, &member_a));
        prop_assert!(!gate.is_current_member(&key_a, &member_b));
        prop_assert!(gate.is_current_member(&key_b, &member_b));
        prop_assert!(!gate.is_current_member(&key_b, &member_a));
        prop_assert!(!gate.is_current_member(&bad_world_key, &founder));

        let policy = if allow_observe {
            BlobPolicy::default().with_observe()
        } else {
            BlobPolicy::default()
        };
        prop_assert!(decide(&gate, &policy, &member_a, &blob_a, Request::Fetch));
        prop_assert!(!decide(&gate, &policy, &member_a, &blob_b, Request::Fetch));
        prop_assert_eq!(decide(&gate, &policy, &member_b, &blob_b, Request::Observe), allow_observe);
    }

    #[test]
    fn refreshing_worlds_snapshot_stability_and_try_refresh_rollback(
        init_b in any::<u8>(),
        next_b in any::<u8>(),
        world_a in "[a-z][a-z0-9_-]{0,10}",
        world_b in "[a-z][a-z0-9_-]{0,10}",
        err_msg in "[a-z ]{3,20}",
    ) {
        prop_assume!(init_b != next_b);
        let h_init = blob_hash(init_b);
        let h_next = blob_hash(next_b);

        let gate = RefreshingWorlds::new(FoldedWorlds::new(
            Worlds::empty(),
            HashMap::from([(h_init, BTreeSet::from([world_a.clone()]))]),
        ));
        let snap = gate
            .snapshot()
            .ok_or_else(|| TestCaseError::fail("unpoisoned lock must return snapshot"))?;
        prop_assert_eq!(snap.worlds_referencing(&h_init), vec![world_a.clone()]);
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(gate.is_blob_indexed(&h_init));
        prop_assert!(!gate.is_group_projection());

        // Failed rebuild preserves the previous fold unchanged.
        let failed: Result<FoldedWorlds, String> = Err(err_msg.clone());
        let res = gate.try_refresh(failed);
        prop_assert_eq!(res, Err(err_msg));
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(gate.is_blob_indexed(&h_init));
        prop_assert_eq!(gate.worlds_referencing(&h_init), vec![world_a.clone()]);

        // Successful rebuild installs the new fold while the prior snapshot stays isolated.
        let next_fold = FoldedWorlds::new(
            Worlds::empty(),
            HashMap::from([(h_next, BTreeSet::from([world_b.clone()]))]),
        );
        let ok_res: Result<(), &str> = gate.try_refresh(Ok(next_fold));
        prop_assert!(ok_res.is_ok());
        prop_assert_eq!(gate.indexed_blob_count(), 1);
        prop_assert!(!gate.is_blob_indexed(&h_init));
        prop_assert!(gate.is_blob_indexed(&h_next));
        prop_assert_eq!(gate.worlds_referencing(&h_next), vec![world_b]);
        prop_assert_eq!(snap.worlds_referencing(&h_init), vec![world_a]);
    }
}
