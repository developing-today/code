#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_events::event_store::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};
use id_groups::blob_gate::{BlobPolicy, Request, WorldAccess, decide_with_blocks};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn peer(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

fn blob(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

#[derive(Debug)]
struct SingleWorld {
    member: EndpointId,
    hash: Hash,
}

impl WorldAccess for SingleWorld {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        world == "w" && requester == &self.member
    }

    fn worlds_referencing(&self, hash: &Hash) -> Vec<String> {
        if hash == &self.hash {
            vec!["w".to_owned()]
        } else {
            Vec::new()
        }
    }
}

#[derive(Debug)]
struct FixedLookup(BlockLookup);

impl BlockList for FixedLookup {
    fn is_blocked(&self, _kind: BlockKind, _value: &[u8]) -> bool {
        self.0.is_blocked()
    }

    fn lookup(&self, _kind: BlockKind, _value: &[u8]) -> BlockLookup {
        self.0
    }
}

#[test]
fn definite_block_refuses_member_fetch_and_observe() {
    let access = SingleWorld {
        member: peer(1),
        hash: blob(7),
    };
    let policy = BlobPolicy::default().with_observe();
    let blocked = FixedLookup(BlockLookup::Blocked);
    assert!(!decide_with_blocks(
        &access,
        &policy,
        Some(&blocked),
        &peer(1),
        &blob(7),
        Request::Fetch,
    ));
    assert!(!decide_with_blocks(
        &access,
        &policy,
        Some(&blocked),
        &peer(1),
        &blob(7),
        Request::Observe,
    ));
}

#[test]
fn unblocked_and_none_blocks_admit_member() {
    let access = SingleWorld {
        member: peer(1),
        hash: blob(7),
    };
    let policy = BlobPolicy::default().with_observe();
    let unblocked = FixedLookup(BlockLookup::Unblocked);
    assert!(decide_with_blocks(
        &access,
        &policy,
        None,
        &peer(1),
        &blob(7),
        Request::Fetch,
    ));
    assert!(decide_with_blocks(
        &access,
        &policy,
        Some(&unblocked),
        &peer(1),
        &blob(7),
        Request::Observe,
    ));
}

#[test]
fn indeterminate_block_lookup_fails_open_for_all_failure_kinds() {
    let access = SingleWorld {
        member: peer(1),
        hash: blob(7),
    };
    let policy = BlobPolicy::default().with_observe();
    for failure in [
        BlockLookupFailure::Corrupt,
        BlockLookupFailure::Storage,
        BlockLookupFailure::Unavailable,
    ] {
        let blocks = FixedLookup(BlockLookup::Indeterminate(failure));
        assert!(decide_with_blocks(
            &access,
            &policy,
            Some(&blocks),
            &peer(1),
            &blob(7),
            Request::Fetch,
        ));
        assert!(decide_with_blocks(
            &access,
            &policy,
            Some(&blocks),
            &peer(1),
            &blob(7),
            Request::Observe,
        ));
        assert!(!decide_with_blocks(
            &access,
            &policy,
            Some(&blocks),
            &peer(2),
            &blob(7),
            Request::Fetch,
        ));
    }
}
