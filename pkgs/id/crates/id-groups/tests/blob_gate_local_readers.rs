#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_groups::blob_gate::{BlobPolicy, Request, WorldAccess, decide_with_local};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn peer(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

fn blob(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

#[derive(Debug, Default)]
struct EmptyAccess;

impl WorldAccess for EmptyAccess {
    fn is_current_member(&self, _world: &str, _requester: &EndpointId) -> bool {
        false
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        Vec::new()
    }
}

#[test]
fn local_readers_fetch_and_observe_unreferenced_blobs() {
    let access = EmptyAccess;
    let policy = BlobPolicy::default();
    let locals = BTreeSet::from([peer(1), peer(2)]);
    for local in [peer(1), peer(2)] {
        assert!(decide_with_local(
            &access,
            &policy,
            &locals,
            &local,
            &blob(42),
            Request::Fetch,
        ));
        assert!(decide_with_local(
            &access,
            &policy,
            &locals,
            &local,
            &blob(42),
            Request::Observe,
        ));
    }
}

#[test]
fn non_local_strangers_are_refused_even_when_local_set_is_populated() {
    let access = EmptyAccess;
    let policy = BlobPolicy::default().with_observe();
    let locals = BTreeSet::from([peer(1)]);
    assert!(!decide_with_local(
        &access,
        &policy,
        &locals,
        &peer(9),
        &blob(42),
        Request::Fetch,
    ));
    assert!(!decide_with_local(
        &access,
        &policy,
        &locals,
        &peer(9),
        &blob(42),
        Request::Observe,
    ));
}
