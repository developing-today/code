#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_groups::blob_gate::{BlobPolicy, Request, WorldAccess, decide, decide_with_local};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

struct StubAccess {
    world: String,
    hash: Hash,
    member: EndpointId,
}

impl WorldAccess for StubAccess {
    fn worlds_referencing(&self, hash: &Hash) -> Vec<String> {
        if *hash == self.hash {
            vec![self.world.clone()]
        } else {
            Vec::new()
        }
    }

    fn is_current_member(&self, world: &str, peer: &EndpointId) -> bool {
        world == self.world && *peer == self.member
    }
}

fn peer(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn blob_policy_default_disables_observe_and_narrow_overrides_world() {
    let default_policy = BlobPolicy::default();
    assert!(!default_policy.observe_allowed("world-a"));

    let policy = BlobPolicy::default()
        .with_observe()
        .narrow_observe("world-private");
    assert!(policy.observe_allowed("world-open"));
    assert!(!policy.observe_allowed("world-private"));
}

#[test]
fn decide_allows_member_fetch_and_respects_observe_policy() {
    let member = peer(1);
    let outsider = peer(2);
    let hash = Hash::new(b"blob-b87");
    let access = StubAccess {
        world: "world-1".to_string(),
        hash,
        member,
    };

    let no_observe = BlobPolicy::default();
    assert!(decide(&access, &no_observe, &member, &hash, Request::Fetch));
    assert!(!decide(
        &access,
        &no_observe,
        &member,
        &hash,
        Request::Observe
    ));
    assert!(!decide(
        &access,
        &no_observe,
        &outsider,
        &hash,
        Request::Fetch
    ));

    let with_observe = BlobPolicy::default().with_observe();
    assert!(decide(
        &access,
        &with_observe,
        &member,
        &hash,
        Request::Observe
    ));
    assert!(!decide(
        &access,
        &with_observe,
        &outsider,
        &hash,
        Request::Observe
    ));
}

#[test]
fn decide_with_local_permits_local_readers_even_for_unreferenced_blobs() {
    let member = peer(1);
    let local = peer(3);
    let unreferenced = Hash::new(b"local-only-b87");
    let access = StubAccess {
        world: "world-1".to_string(),
        hash: Hash::new(b"other-blob"),
        member,
    };
    let policy = BlobPolicy::default();
    let locals = BTreeSet::from([local]);

    assert!(decide_with_local(
        &access,
        &policy,
        &locals,
        &local,
        &unreferenced,
        Request::Fetch
    ));
    assert!(decide_with_local(
        &access,
        &policy,
        &locals,
        &local,
        &unreferenced,
        Request::Observe
    ));
    assert!(!decide_with_local(
        &access,
        &policy,
        &locals,
        &member,
        &unreferenced,
        Request::Fetch
    ));
}
