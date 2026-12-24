#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::block_list::{BlockKind, BlockList, BlockLookup};
use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use iroh_base::{EndpointId, SecretKey};
use std::sync::Arc;

#[derive(Debug)]
struct StaticAccess {
    allowed: EndpointId,
}

impl WorldAccess for StaticAccess {
    fn is_current_member(&self, world: &str, peer: &EndpointId) -> bool {
        world == "alpha" && *peer == self.allowed
    }

    fn worlds_referencing(&self, _hash: &iroh_blobs::Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug)]
struct SinglePeerBlock {
    blocked: EndpointId,
}

impl BlockList for SinglePeerBlock {
    fn is_blocked(&self, kind: BlockKind, key: &[u8]) -> bool {
        matches!(self.lookup(kind, key), BlockLookup::Blocked)
    }

    fn lookup(&self, kind: BlockKind, key: &[u8]) -> BlockLookup {
        if kind == BlockKind::PeerKey && key == self.blocked.as_bytes() {
            BlockLookup::Blocked
        } else {
            BlockLookup::Unblocked
        }
    }
}

#[test]
fn pull_policy_open_and_members_gate_behavior() {
    let member = SecretKey::from_bytes(&[1u8; 32]).public();
    let outsider = SecretKey::from_bytes(&[2u8; 32]).public();
    let access = Arc::new(StaticAccess { allowed: member });

    assert_eq!(PullPolicy::default(), PullPolicy::Open);

    let open_gate = PullGate::new(PullPolicy::Open, "alpha", Arc::clone(&access));
    assert_eq!(open_gate.world(), "alpha");
    assert!(open_gate.admits(&member));
    assert!(open_gate.admits(&outsider));

    let members_gate = PullGate::new(PullPolicy::Members, "alpha", Arc::clone(&access));
    assert!(members_gate.admits(&member));
    assert!(!members_gate.admits(&outsider));

    let blocked_gate = members_gate.with_blocks(Arc::new(SinglePeerBlock { blocked: member }));
    assert!(blocked_gate.peer_blocked(&member));
    assert!(!blocked_gate.admits(&member));
    assert!(!blocked_gate.topic_tag_blocked(b"alpha"));

    let refused = PullRefused("denied".to_owned());
    assert_eq!(refused.0, "denied");
}
