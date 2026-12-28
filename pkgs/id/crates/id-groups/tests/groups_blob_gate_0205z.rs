//! Group blob-gate observe policy toggling, non-member denial, and disjoint
//! world membership isolation tests for `id-groups` (Refs #4403, #3447).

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
struct MockWorldAccess {
    members: Vec<(String, EndpointId)>,
    refs: Vec<(Hash, String)>,
}

impl WorldAccess for MockWorldAccess {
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
fn observe_enabled_policy_permits_member_observe_while_denying_non_members() {
    let access = MockWorldAccess {
        members: vec![("world-a".to_owned(), peer(1))],
        refs: vec![(blob(11), "world-a".to_owned())],
    };
    let policy = BlobPolicy::default().with_observe();
    assert!(policy.observe_allowed("world-a"));

    assert!(decide(
        &access,
        &policy,
        &peer(1),
        &blob(11),
        Request::Fetch
    ));
    assert!(decide(
        &access,
        &policy,
        &peer(1),
        &blob(11),
        Request::Observe
    ));

    // Non-member peer is denied for both Fetch and Observe even with observe enabled.
    assert!(!decide(
        &access,
        &policy,
        &peer(2),
        &blob(11),
        Request::Fetch
    ));
    assert!(!decide(
        &access,
        &policy,
        &peer(2),
        &blob(11),
        Request::Observe
    ));
}

#[test]
fn disjoint_worlds_isolate_blob_fetch_and_observe_access_strictly() {
    let access = MockWorldAccess {
        members: vec![
            ("world-a".to_owned(), peer(1)),
            ("world-b".to_owned(), peer(2)),
        ],
        refs: vec![
            (blob(21), "world-a".to_owned()),
            (blob(22), "world-b".to_owned()),
        ],
    };
    let policy = BlobPolicy::default().with_observe();

    // peer(1) can access world-a's blob(21) but not world-b's blob(22).
    assert!(decide(
        &access,
        &policy,
        &peer(1),
        &blob(21),
        Request::Fetch
    ));
    assert!(decide(
        &access,
        &policy,
        &peer(1),
        &blob(21),
        Request::Observe
    ));
    assert!(!decide(
        &access,
        &policy,
        &peer(1),
        &blob(22),
        Request::Fetch
    ));
    assert!(!decide(
        &access,
        &policy,
        &peer(1),
        &blob(22),
        Request::Observe
    ));

    // peer(2) can access world-b's blob(22) but not world-a's blob(21).
    assert!(decide(
        &access,
        &policy,
        &peer(2),
        &blob(22),
        Request::Fetch
    ));
    assert!(!decide(
        &access,
        &policy,
        &peer(2),
        &blob(21),
        Request::Fetch
    ));
}
