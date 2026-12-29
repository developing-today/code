//! Integration tests for `id-events` `PullPolicy` and `PullGate` operator block composition.
//!
//! Verifies `PullPolicy` labels/predicates, live membership gating, peer and topic-tag block
//! enforcement, explicit fail-open handling for `BlockLookup::Indeterminate`, and `PullRefused`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use id_core::block_list::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};
use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

#[derive(Debug)]
struct DynamicAccess {
    world: String,
    member: EndpointId,
    active: AtomicBool,
}

impl WorldAccess for DynamicAccess {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        world == self.world && *requester == self.member && self.active.load(Ordering::SeqCst)
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug)]
struct ConfigurableBlocks {
    peer_result: BlockLookup,
    topic_result: BlockLookup,
}

impl BlockList for ConfigurableBlocks {
    fn is_blocked(&self, kind: BlockKind, key: &[u8]) -> bool {
        matches!(self.lookup(kind, key), BlockLookup::Blocked)
    }

    fn lookup(&self, kind: BlockKind, _key: &[u8]) -> BlockLookup {
        match kind {
            BlockKind::PeerKey => self.peer_result,
            BlockKind::TopicTag => self.topic_result,
            _ => BlockLookup::Unblocked,
        }
    }
}

#[test]
fn pull_policy_predicates_and_live_membership_removal() {
    assert!(PullPolicy::Open.is_open());
    assert!(!PullPolicy::Open.is_members());
    assert_eq!(PullPolicy::Open.as_str(), "open");

    assert!(!PullPolicy::Members.is_open());
    assert!(PullPolicy::Members.is_members());
    assert_eq!(PullPolicy::Members.as_str(), "members");

    let member = SecretKey::from_bytes(&[0x11_u8; 32]).public();
    let outsider = SecretKey::from_bytes(&[0x22_u8; 32]).public();
    let access = Arc::new(DynamicAccess {
        world: "fleet-sync".to_owned(),
        member,
        active: AtomicBool::new(true),
    });

    let gate = PullGate::new(PullPolicy::Members, "fleet-sync", Arc::clone(&access));
    assert_eq!(gate.world(), "fleet-sync");
    assert_eq!(gate.policy(), PullPolicy::Members);
    assert!(!gate.has_blocks());
    assert!(!gate.world_blocked());
    assert!(!gate.peer_blocked(&member));
    assert_eq!(gate.peer_lookup(&member), None);
    assert_eq!(gate.topic_tag_lookup(b"fleet-sync"), None);

    assert!(gate.admits(&member));
    assert!(!gate.admits(&outsider));

    // Removing the member takes effect immediately on the next check.
    access.active.store(false, Ordering::SeqCst);
    assert!(!gate.admits(&member));
}

#[test]
fn pull_gate_blocks_narrow_open_policy_for_peer_and_world_topic() {
    let peer = SecretKey::from_bytes(&[0x33_u8; 32]).public();
    let access = Arc::new(DynamicAccess {
        world: "cloud-world".to_owned(),
        member: peer,
        active: AtomicBool::new(true),
    });

    let peer_blocked_gate = PullGate::new(PullPolicy::Open, "cloud-world", Arc::clone(&access))
        .with_blocks(Arc::new(ConfigurableBlocks {
            peer_result: BlockLookup::Blocked,
            topic_result: BlockLookup::Unblocked,
        }));
    assert!(peer_blocked_gate.has_blocks());
    assert!(peer_blocked_gate.peer_blocked(&peer));
    assert!(!peer_blocked_gate.world_blocked());
    assert_eq!(
        peer_blocked_gate.peer_lookup(&peer),
        Some(BlockLookup::Blocked)
    );
    assert!(!peer_blocked_gate.admits(&peer));

    let topic_blocked_gate = PullGate::new(PullPolicy::Open, "cloud-world", access).with_blocks(
        Arc::new(ConfigurableBlocks {
            peer_result: BlockLookup::Unblocked,
            topic_result: BlockLookup::Blocked,
        }),
    );
    assert!(!topic_blocked_gate.peer_blocked(&peer));
    assert!(topic_blocked_gate.world_blocked());
    assert_eq!(
        topic_blocked_gate.topic_tag_lookup(b"cloud-world"),
        Some(BlockLookup::Blocked)
    );
    assert!(!topic_blocked_gate.admits(&peer));
}

#[test]
fn pull_gate_fails_open_on_indeterminate_block_lookup_and_preserves_pull_refused() {
    let peer = SecretKey::from_bytes(&[0x44_u8; 32]).public();
    let access = Arc::new(DynamicAccess {
        world: "resilient-world".to_owned(),
        member: peer,
        active: AtomicBool::new(true),
    });

    let indeterminate_gate = PullGate::new(PullPolicy::Members, "resilient-world", access)
        .with_blocks(Arc::new(ConfigurableBlocks {
            peer_result: BlockLookup::Indeterminate(BlockLookupFailure::Storage),
            topic_result: BlockLookup::Indeterminate(BlockLookupFailure::Unavailable),
        }));

    assert_eq!(
        indeterminate_gate.peer_lookup(&peer),
        Some(BlockLookup::Indeterminate(BlockLookupFailure::Storage))
    );
    assert_eq!(
        indeterminate_gate.topic_tag_lookup(b"resilient-world"),
        Some(BlockLookup::Indeterminate(BlockLookupFailure::Unavailable))
    );
    assert!(!indeterminate_gate.peer_blocked(&peer));
    assert!(!indeterminate_gate.world_blocked());
    // Explicit fail-open policy (#8750): indeterminate lookups do not block an authorized member.
    assert!(indeterminate_gate.admits(&peer));

    let refused = PullRefused("resilient-world".to_owned());
    assert_eq!(refused.world(), "resilient-world");
    assert!(refused.to_string().contains("resilient-world"));
}
