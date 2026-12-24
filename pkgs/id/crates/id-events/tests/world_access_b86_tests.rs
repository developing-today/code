#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use id_events::event_sync::{CLOSE_WAIT, SESSION_DEADLINE, SYNC_INTERVAL, gate, open_gate};
use id_events::pull_policy::PullPolicy;
use id_events::world_access::WorldAccess;
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

struct MultiWorld {
    member: EndpointId,
}

impl WorldAccess for MultiWorld {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        world == "alpha" && *requester == self.member
    }

    fn worlds_referencing(&self, hash: &Hash) -> Vec<String> {
        if *hash == Hash::from_bytes([1u8; 32]) {
            vec!["alpha".to_owned(), "beta".to_owned()]
        } else {
            Vec::new()
        }
    }
}

fn peer(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn event_sync_timing_constants_are_positive_and_ordered() {
    assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));
    assert_eq!(SYNC_INTERVAL, Duration::from_secs(30));
    assert_eq!(CLOSE_WAIT, Duration::from_secs(5));
    assert!(SESSION_DEADLINE > SYNC_INTERVAL);
    assert!(SYNC_INTERVAL > CLOSE_WAIT);
}

#[test]
fn event_sync_open_gate_and_members_gate_enforce_no_worlds_baseline() {
    let any_peer = peer(9);
    let open = open_gate();
    assert_eq!(open.world(), "local-events");
    assert!(open.admits(&any_peer));

    let members_only = gate(PullPolicy::Members);
    assert_eq!(members_only.world(), "local-events");
    assert!(!members_only.admits(&any_peer));
}

#[test]
fn world_access_trait_resolves_membership_and_referencing_worlds() {
    let m = peer(10);
    let other = peer(11);
    let access = MultiWorld { member: m };

    assert!(access.is_current_member("alpha", &m));
    assert!(!access.is_current_member("alpha", &other));
    assert!(!access.is_current_member("beta", &m));
    assert_eq!(
        access.worlds_referencing(&Hash::from_bytes([1u8; 32])),
        vec!["alpha".to_owned(), "beta".to_owned()]
    );
    assert!(
        access
            .worlds_referencing(&Hash::from_bytes([2u8; 32]))
            .is_empty()
    );
}
