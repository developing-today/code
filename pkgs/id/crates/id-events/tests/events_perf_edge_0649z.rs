#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use id_core::block_list::{BlockKind, BlockList, BlockLookup};
use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use iroh_base::{EndpointId, SecretKey};

#[derive(Debug)]
struct LiveAccess {
    member: EndpointId,
    active: AtomicBool,
}

impl WorldAccess for LiveAccess {
    fn is_current_member(&self, world: &str, peer: &EndpointId) -> bool {
        world == "world-0649z" && *peer == self.member && self.active.load(Ordering::SeqCst)
    }

    fn worlds_referencing(&self, _hash: &iroh_blobs::Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug)]
struct LiveBlockList {
    peer: EndpointId,
    block_peer: AtomicBool,
    block_topic: AtomicBool,
}

impl BlockList for LiveBlockList {
    fn is_blocked(&self, kind: BlockKind, key: &[u8]) -> bool {
        matches!(self.lookup(kind, key), BlockLookup::Blocked)
    }

    fn lookup(&self, kind: BlockKind, key: &[u8]) -> BlockLookup {
        if kind == BlockKind::PeerKey
            && self.block_peer.load(Ordering::SeqCst)
            && key == self.peer.as_bytes()
        {
            BlockLookup::Blocked
        } else if kind == BlockKind::TopicTag
            && self.block_topic.load(Ordering::SeqCst)
            && key == b"world-0649z"
        {
            BlockLookup::Blocked
        } else {
            BlockLookup::Unblocked
        }
    }
}

#[test]
fn pull_policy_predicates_and_stable_labels() {
    assert!(PullPolicy::Open.is_open());
    assert!(!PullPolicy::Open.is_members());
    assert_eq!(PullPolicy::Open.as_str(), "open");

    assert!(PullPolicy::Members.is_members());
    assert!(!PullPolicy::Members.is_open());
    assert_eq!(PullPolicy::Members.as_str(), "members");

    let refused = PullRefused("world-0649z".to_owned());
    assert_eq!(refused.world(), "world-0649z");
}

#[test]
fn pull_gate_consults_membership_and_blocklist_live_on_each_check() {
    let peer = SecretKey::from_bytes(&[7u8; 32]).public();
    let access = Arc::new(LiveAccess {
        member: peer,
        active: AtomicBool::new(true),
    });

    let base_gate = PullGate::new(PullPolicy::Members, "world-0649z", Arc::clone(&access));
    assert_eq!(base_gate.policy(), PullPolicy::Members);
    assert!(!base_gate.has_blocks());
    assert!(!base_gate.world_blocked());
    assert!(base_gate.peer_lookup(&peer).is_none());
    assert!(base_gate.topic_tag_lookup(b"world-0649z").is_none());
    assert!(base_gate.admits(&peer));

    // Revoking membership takes effect immediately on the next admits() call.
    access.active.store(false, Ordering::SeqCst);
    assert!(!base_gate.admits(&peer));
    access.active.store(true, Ordering::SeqCst);
    assert!(base_gate.admits(&peer));

    // Operator blocks narrow even PullPolicy::Open live without rebuilding the gate.
    let blocks = Arc::new(LiveBlockList {
        peer,
        block_peer: AtomicBool::new(false),
        block_topic: AtomicBool::new(false),
    });
    let open_gate = PullGate::new(PullPolicy::Open, "world-0649z", Arc::clone(&access))
        .with_blocks(Arc::clone(&blocks));
    assert!(open_gate.has_blocks());
    assert!(open_gate.admits(&peer));

    blocks.block_peer.store(true, Ordering::SeqCst);
    assert!(open_gate.peer_blocked(&peer));
    assert_eq!(open_gate.peer_lookup(&peer), Some(BlockLookup::Blocked));
    assert!(!open_gate.admits(&peer));

    blocks.block_peer.store(false, Ordering::SeqCst);
    blocks.block_topic.store(true, Ordering::SeqCst);
    assert!(open_gate.world_blocked());
    assert!(open_gate.topic_tag_blocked(b"world-0649z"));
    assert_eq!(
        open_gate.topic_tag_lookup(b"world-0649z"),
        Some(BlockLookup::Blocked)
    );
    assert!(!open_gate.admits(&peer));
}
