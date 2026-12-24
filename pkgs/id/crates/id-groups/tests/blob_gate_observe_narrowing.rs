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
fn narrow_observe_disables_only_named_world() {
    let policy = BlobPolicy::default()
        .with_observe()
        .narrow_observe("secret-world");
    assert!(!policy.observe_allowed("secret-world"));
    assert!(policy.observe_allowed("public-world"));
}

#[test]
fn narrow_observe_blocks_observe_without_blocking_fetch() {
    let access = MemAccess {
        members: vec![("w1".to_owned(), peer(1))],
        refs: vec![(blob(1), "w1".to_owned())],
    };
    let policy = BlobPolicy::default().with_observe().narrow_observe("w1");
    assert!(!decide(
        &access,
        &policy,
        &peer(1),
        &blob(1),
        Request::Observe
    ));
    assert!(decide(&access, &policy, &peer(1), &blob(1), Request::Fetch));
}

#[test]
fn overlapping_non_narrowed_world_still_permits_observe() {
    let access = MemAccess {
        members: vec![("w1".to_owned(), peer(1)), ("w2".to_owned(), peer(1))],
        refs: vec![(blob(2), "w1".to_owned()), (blob(2), "w2".to_owned())],
    };
    let policy = BlobPolicy::default().with_observe().narrow_observe("w1");
    assert!(decide(
        &access,
        &policy,
        &peer(1),
        &blob(2),
        Request::Observe
    ));
    assert!(!decide(
        &access,
        &policy,
        &peer(2),
        &blob(2),
        Request::Observe
    ));
}

#[test]
fn narrowing_without_server_observe_stays_off() {
    let policy = BlobPolicy::default().narrow_observe("w1");
    assert!(!policy.observe_allowed("w1"));
    assert!(!policy.observe_allowed("w2"));
}
