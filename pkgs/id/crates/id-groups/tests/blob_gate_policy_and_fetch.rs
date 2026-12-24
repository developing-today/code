#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::blob_gate::{BlobPolicy, Request, WorldAccess, decide};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn peer(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

fn blob(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

#[derive(Debug, Default)]
struct MemAccess {
    members: Vec<(String, EndpointId)>,
    refs: Vec<(Hash, String)>,
}

impl WorldAccess for MemAccess {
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

#[test]
fn default_policy_denies_observe_but_allows_member_fetch() {
    let access = MemAccess {
        members: vec![("alpha".to_owned(), peer(1))],
        refs: vec![(blob(10), "alpha".to_owned())],
    };
    let policy = BlobPolicy::default();
    assert!(!policy.observe_allowed("alpha"));
    assert!(decide(
        &access,
        &policy,
        &peer(1),
        &blob(10),
        Request::Fetch
    ));
    assert!(!decide(
        &access,
        &policy,
        &peer(1),
        &blob(10),
        Request::Observe
    ));
}

#[test]
fn multi_world_reference_grants_fetch_to_member_of_any_referencing_world() {
    let access = MemAccess {
        members: vec![("beta".to_owned(), peer(2))],
        refs: vec![
            (blob(20), "alpha".to_owned()),
            (blob(20), "beta".to_owned()),
        ],
    };
    let policy = BlobPolicy::default();
    assert!(decide(
        &access,
        &policy,
        &peer(2),
        &blob(20),
        Request::Fetch
    ));
    assert!(!decide(
        &access,
        &policy,
        &peer(3),
        &blob(20),
        Request::Fetch
    ));
}

#[test]
fn unreferenced_hash_is_refused_for_all_peers() {
    let access = MemAccess {
        members: vec![("alpha".to_owned(), peer(1))],
        refs: vec![(blob(10), "alpha".to_owned())],
    };
    let policy = BlobPolicy::default().with_observe();
    assert!(!decide(
        &access,
        &policy,
        &peer(1),
        &blob(99),
        Request::Fetch
    ));
    assert!(!decide(
        &access,
        &policy,
        &peer(1),
        &blob(99),
        Request::Observe
    ));
}
