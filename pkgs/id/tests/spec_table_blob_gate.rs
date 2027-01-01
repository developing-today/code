#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test tables for `id::blob_gate`.
//!
//! Covers `BlobPolicy` (`with_observe`, `narrow_observe`, `observe_allowed`),
//! `decide`, `decide_with_blocks` (including `BlockLookup::Blocked`,
//! `BlockLookup::Unblocked`, and fail-open `BlockLookup::Indeterminate`),
//! and `decide_with_local`.

use std::collections::{BTreeSet, HashSet};

use id::blob_gate::{
    BlobPolicy, Request, WorldAccess, decide, decide_with_blocks, decide_with_local,
};
use id::event_store::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn peer(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

fn blob(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

#[derive(Debug, Default)]
struct TableAccess {
    members: Vec<(String, EndpointId)>,
    refs: Vec<(Hash, String)>,
}

impl WorldAccess for TableAccess {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        self.members
            .iter()
            .any(|(w, m)| w == world && m == requester)
    }

    fn worlds_referencing(&self, hash: &Hash) -> Vec<String> {
        self.refs
            .iter()
            .filter(|(h, _)| h == hash)
            .map(|(_, w)| w.clone())
            .collect()
    }
}

#[derive(Debug)]
struct StubBlockList {
    blocked_peers: HashSet<[u8; 32]>,
    indeterminate: Option<BlockLookupFailure>,
}

impl BlockList for StubBlockList {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        matches!(kind, BlockKind::PeerKey)
            && <[u8; 32]>::try_from(value).is_ok_and(|key| self.blocked_peers.contains(&key))
    }

    fn lookup(&self, kind: BlockKind, value: &[u8]) -> BlockLookup {
        if let Some(failure) = self.indeterminate {
            return BlockLookup::Indeterminate(failure);
        }
        if self.is_blocked(kind, value) {
            BlockLookup::Blocked
        } else {
            BlockLookup::Unblocked
        }
    }
}

#[test]
fn table_blob_policy_observe_matrix() {
    let default_policy = BlobPolicy::default();
    let observe_all = BlobPolicy::default().with_observe();
    let narrowed_alpha = BlobPolicy::default().with_observe().narrow_observe("alpha");
    let narrowed_without_observe = BlobPolicy::default().narrow_observe("alpha");

    let cases = [
        ("default_alpha", &default_policy, "alpha", false),
        ("default_beta", &default_policy, "beta", false),
        ("observe_all_alpha", &observe_all, "alpha", true),
        ("observe_all_beta", &observe_all, "beta", true),
        (
            "narrowed_alpha_blocks_alpha",
            &narrowed_alpha,
            "alpha",
            false,
        ),
        ("narrowed_alpha_allows_beta", &narrowed_alpha, "beta", true),
        (
            "narrowed_without_observe_still_false",
            &narrowed_without_observe,
            "beta",
            false,
        ),
    ];

    for (name, policy, world, expected) in cases {
        assert_eq!(
            policy.observe_allowed(world),
            expected,
            "observe_allowed mismatch for case {name}"
        );
    }
}

#[test]
fn table_decide_membership_and_observe_rules() {
    let access = TableAccess {
        members: vec![
            ("alpha".to_owned(), peer(1)),
            ("beta".to_owned(), peer(1)),
            ("beta".to_owned(), peer(2)),
        ],
        refs: vec![
            (blob(10), "alpha".to_owned()),
            (blob(20), "alpha".to_owned()),
            (blob(20), "beta".to_owned()),
        ],
    };

    let policy_no_obs = BlobPolicy::default();
    let policy_narrow_alpha = BlobPolicy::default().with_observe().narrow_observe("alpha");

    let cases = [
        (
            "member_fetch_alpha",
            &policy_no_obs,
            1,
            10,
            Request::Fetch,
            true,
        ),
        (
            "member_observe_default_off",
            &policy_no_obs,
            1,
            10,
            Request::Observe,
            false,
        ),
        (
            "member_observe_narrowed_single_world",
            &policy_narrow_alpha,
            1,
            10,
            Request::Observe,
            false,
        ),
        (
            "member_observe_allowed_via_second_world",
            &policy_narrow_alpha,
            1,
            20,
            Request::Observe,
            true,
        ),
        (
            "peer2_denied_alpha_only_blob",
            &policy_narrow_alpha,
            2,
            10,
            Request::Fetch,
            false,
        ),
        (
            "peer2_allowed_shared_blob_via_beta",
            &policy_narrow_alpha,
            2,
            20,
            Request::Observe,
            true,
        ),
        (
            "stranger_denied_fetch",
            &policy_narrow_alpha,
            9,
            20,
            Request::Fetch,
            false,
        ),
        (
            "member_denied_unreferenced_blob",
            &policy_narrow_alpha,
            1,
            99,
            Request::Fetch,
            false,
        ),
    ];

    for (name, policy, requester_seed, hash_seed, req, expected) in cases {
        assert_eq!(
            decide(
                &access,
                policy,
                &peer(requester_seed),
                &blob(hash_seed),
                req
            ),
            expected,
            "decide mismatch for case {name}"
        );
    }
}

#[test]
fn table_decide_with_blocks_enforces_block_and_fails_open_on_indeterminate() {
    let access = TableAccess {
        members: vec![("docs".to_owned(), peer(1)), ("docs".to_owned(), peer(2))],
        refs: vec![(blob(5), "docs".to_owned())],
    };
    let policy = BlobPolicy::default().with_observe();

    let blocks_peer1 = StubBlockList {
        blocked_peers: HashSet::from([*peer(1).as_bytes()]),
        indeterminate: None,
    };
    let blocks_storage_err = StubBlockList {
        blocked_peers: HashSet::new(),
        indeterminate: Some(BlockLookupFailure::Storage),
    };
    let blocks_corrupt_err = StubBlockList {
        blocked_peers: HashSet::new(),
        indeterminate: Some(BlockLookupFailure::Corrupt),
    };

    // Definite block refuses both fetch and observe for a current member.
    for req in [Request::Fetch, Request::Observe] {
        assert!(!decide_with_blocks(
            &access,
            &policy,
            Some(&blocks_peer1),
            &peer(1),
            &blob(5),
            req,
        ));
        // Unblocked member is still admitted.
        assert!(decide_with_blocks(
            &access,
            &policy,
            Some(&blocks_peer1),
            &peer(2),
            &blob(5),
            req,
        ));
        // Indeterminate lookup fails open for authorized members, still denies strangers.
        assert!(decide_with_blocks(
            &access,
            &policy,
            Some(&blocks_storage_err),
            &peer(1),
            &blob(5),
            req,
        ));
        assert!(decide_with_blocks(
            &access,
            &policy,
            Some(&blocks_corrupt_err),
            &peer(1),
            &blob(5),
            req,
        ));
        assert!(!decide_with_blocks(
            &access,
            &policy,
            Some(&blocks_storage_err),
            &peer(9),
            &blob(5),
            req,
        ));
    }
}

#[test]
fn table_decide_with_local_grants_operator_keys_only() {
    let empty_access = TableAccess::default();
    let default_policy = BlobPolicy::default();
    let local_readers = BTreeSet::from([peer(7)]);

    let cases = [
        ("local_fetch_unreferenced", 7, 42, Request::Fetch, true),
        ("local_observe_unreferenced", 7, 42, Request::Observe, true),
        ("remote_fetch_unreferenced", 8, 42, Request::Fetch, false),
        (
            "remote_observe_unreferenced",
            8,
            42,
            Request::Observe,
            false,
        ),
    ];

    for (name, requester_seed, hash_seed, req, expected) in cases {
        assert_eq!(
            decide_with_local(
                &empty_access,
                &default_policy,
                &local_readers,
                &peer(requester_seed),
                &blob(hash_seed),
                req,
            ),
            expected,
            "decide_with_local mismatch for case {name}"
        );
    }
}
