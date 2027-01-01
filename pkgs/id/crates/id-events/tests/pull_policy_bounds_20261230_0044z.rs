//! Integration tests for `id_events::pull_policy` covering `PullPolicy`
//! predicates, live membership revocation, topic-tag world blocking, and
//! operator block-list composition.
//!
//! Refs #2245, Refs #8750.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use id_core::block_list::{BlockKind, BlockList, BlockLookup};
use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use iroh_base::{EndpointId, SecretKey};

#[derive(Debug)]
struct ToggleMembership {
    member: EndpointId,
    active: AtomicBool,
}

impl WorldAccess for ToggleMembership {
    fn is_current_member(&self, world: &str, peer: &EndpointId) -> bool {
        world == "cloud-world" && *peer == self.member && self.active.load(Ordering::SeqCst)
    }

    fn worlds_referencing(&self, _hash: &iroh_blobs::Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug)]
struct ToggleBlockList {
    blocked_peer: EndpointId,
    peer_blocked: AtomicBool,
    blocked_topic: String,
    topic_blocked: AtomicBool,
}

impl BlockList for ToggleBlockList {
    fn is_blocked(&self, kind: BlockKind, key: &[u8]) -> bool {
        matches!(self.lookup(kind, key), BlockLookup::Blocked)
    }

    fn lookup(&self, kind: BlockKind, key: &[u8]) -> BlockLookup {
        match kind {
            BlockKind::PeerKey
                if self.peer_blocked.load(Ordering::SeqCst)
                    && key == self.blocked_peer.as_bytes() =>
            {
                BlockLookup::Blocked
            }
            BlockKind::TopicTag
                if self.topic_blocked.load(Ordering::SeqCst)
                    && key == self.blocked_topic.as_bytes() =>
            {
                BlockLookup::Blocked
            }
            _ => BlockLookup::Unblocked,
        }
    }
}

#[test]
fn pull_policy_predicates_and_refused_accessor_match_contract() {
    assert_eq!(PullPolicy::default(), PullPolicy::Open);
    assert!(PullPolicy::Open.is_open());
    assert!(!PullPolicy::Open.is_members());
    assert_eq!(PullPolicy::Open.as_str(), "open");

    assert!(!PullPolicy::Members.is_open());
    assert!(PullPolicy::Members.is_members());
    assert_eq!(PullPolicy::Members.as_str(), "members");

    let refused = PullRefused(String::from("cloud-world"));
    assert_eq!(refused.world(), "cloud-world");
    assert!(format!("{refused}").contains("cloud-world"));
}

#[test]
fn members_gate_observes_live_membership_revocation_and_reinstatement() {
    let member = SecretKey::from_bytes(&[11_u8; 32]).public();
    let outsider = SecretKey::from_bytes(&[22_u8; 32]).public();
    let access = Arc::new(ToggleMembership {
        member,
        active: AtomicBool::new(true),
    });

    let gate = PullGate::new(PullPolicy::Members, "cloud-world", Arc::clone(&access));
    assert_eq!(gate.policy(), PullPolicy::Members);
    assert_eq!(gate.world(), "cloud-world");
    assert!(!gate.has_blocks());
    assert!(!gate.world_blocked());
    assert!(!gate.peer_blocked(&member));
    assert_eq!(gate.peer_lookup(&member), None);

    assert!(gate.admits(&member));
    assert!(!gate.admits(&outsider));

    // Revoking membership takes effect on the next check without rebuilding the gate.
    access.active.store(false, Ordering::SeqCst);
    assert!(!gate.admits(&member));

    // Reinstating membership admits again immediately.
    access.active.store(true, Ordering::SeqCst);
    assert!(gate.admits(&member));
}

#[test]
fn operator_block_list_narrows_open_and_members_gates_live() {
    let peer_a = SecretKey::from_bytes(&[33_u8; 32]).public();
    let peer_b = SecretKey::from_bytes(&[44_u8; 32]).public();
    let access = Arc::new(ToggleMembership {
        member: peer_a,
        active: AtomicBool::new(true),
    });
    let blocks = Arc::new(ToggleBlockList {
        blocked_peer: peer_a,
        peer_blocked: AtomicBool::new(false),
        blocked_topic: String::from("cloud-world"),
        topic_blocked: AtomicBool::new(false),
    });

    let open_gate = PullGate::new(PullPolicy::Open, "cloud-world", Arc::clone(&access))
        .with_blocks(Arc::clone(&blocks) as Arc<dyn BlockList>);

    assert!(open_gate.has_blocks());
    assert!(open_gate.admits(&peer_a));
    assert!(open_gate.admits(&peer_b));

    // Blocking peer_a by key refuses peer_a even under Open policy, while peer_b stays admitted.
    blocks.peer_blocked.store(true, Ordering::SeqCst);
    assert!(open_gate.peer_blocked(&peer_a));
    assert_eq!(open_gate.peer_lookup(&peer_a), Some(BlockLookup::Blocked));
    assert!(!open_gate.admits(&peer_a));
    assert!(open_gate.admits(&peer_b));

    // Blocking the world name as a topic tag refuses every peer, even unblocked peer_b.
    blocks.topic_blocked.store(true, Ordering::SeqCst);
    assert!(open_gate.world_blocked());
    assert!(open_gate.topic_tag_blocked(b"cloud-world"));
    assert!(!open_gate.admits(&peer_b));

    // Unblocking both restores admission on the very next check.
    blocks.peer_blocked.store(false, Ordering::SeqCst);
    blocks.topic_blocked.store(false, Ordering::SeqCst);
    assert!(!open_gate.world_blocked());
    assert!(open_gate.admits(&peer_a));
    assert!(open_gate.admits(&peer_b));
}
