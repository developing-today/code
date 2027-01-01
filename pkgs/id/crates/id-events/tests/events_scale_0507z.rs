//! Pull-policy and PullGate admission regression tests for `id-events`.

use std::collections::BTreeSet;
use std::sync::Arc;

use id_events::pull_policy::{PullGate, PullPolicy};
use id_events::world_access::WorldAccess;
use iroh_base::EndpointId;

struct StaticAccess {
    world: String,
    members: BTreeSet<EndpointId>,
}

impl WorldAccess for StaticAccess {
    fn is_current_member(&self, world: &str, peer: &EndpointId) -> bool {
        world == self.world && self.members.contains(peer)
    }

    // Runtime adjudication (lane C r2): the trait gained
    // worlds_referencing on main; this fixture's world references no
    // blobs, and the pull-policy scenarios below do not exercise it.
    fn worlds_referencing(&self, _hash: &iroh_blobs::Hash) -> Vec<String> {
        Vec::new()
    }
}

fn peer_from_byte(seed: u8) -> Result<EndpointId, Box<dyn std::error::Error>> {
    let secret = iroh_base::SecretKey::from_bytes(&[seed; 32]);
    Ok(secret.public())
}

#[test]
fn pull_policy_and_gate_enforce_open_and_members_semantics_across_peers()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(PullPolicy::default(), PullPolicy::Open);
    assert!(PullPolicy::Open.is_open());
    assert!(!PullPolicy::Open.is_members());
    assert_eq!(PullPolicy::Open.as_str(), "open");

    assert!(PullPolicy::Members.is_members());
    assert!(!PullPolicy::Members.is_open());
    assert_eq!(PullPolicy::Members.as_str(), "members");

    let mut members = BTreeSet::new();
    for seed in 1u8..=16u8 {
        members.insert(peer_from_byte(seed)?);
    }
    let outsider = peer_from_byte(99)?;

    let access = Arc::new(StaticAccess {
        world: "world-scale-0507z".to_owned(),
        members,
    });

    for seed in 1u8..=16u8 {
        let peer = peer_from_byte(seed)?;
        assert!(PullPolicy::Open.admits(access.as_ref(), "world-scale-0507z", &peer));
        assert!(PullPolicy::Members.admits(access.as_ref(), "world-scale-0507z", &peer));
        assert!(!PullPolicy::Members.admits(access.as_ref(), "other-world", &peer));
    }

    assert!(PullPolicy::Open.admits(access.as_ref(), "world-scale-0507z", &outsider));
    assert!(!PullPolicy::Members.admits(access.as_ref(), "world-scale-0507z", &outsider));

    let gate = PullGate::new(
        PullPolicy::Members,
        "world-scale-0507z",
        Arc::clone(&access),
    );
    assert_eq!(gate.world(), "world-scale-0507z");
    assert_eq!(gate.policy(), PullPolicy::Members);
    assert!(!gate.has_blocks());
    Ok(())
}
