//! Additive, panic-free integration tests for `id_events::pull_policy`
//! (`PullGate`, `PullPolicy`, `PullRefused`, and `BlockList` enforcement) (`#4405`).
//!
//! # ABI.md Drift Audit (`2027-01-01T01:09:59Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `5089b6950d39ebe8d43377838caf2152deb1e973`.
//!
//! - **Surface**: Pure Rust `id-events` integration test suite for `pull_policy` (`PullGate`,
//!   `PullPolicy`, `PullRefused`, `BlockList`); defines no `extern "C"`, `#[no_mangle]`,
//!   `roc_fx_*`, or `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest calling-convention boundary is
//!   crossed by this test module.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use id_store::event_types::{BlockKind, BlockList, BlockLookup};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn peer_id(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[derive(Debug)]
struct ToggleAccess {
    world: String,
    member: [u8; 32],
    active: AtomicBool,
}

impl ToggleAccess {
    fn new(world: &str, member: EndpointId) -> Arc<Self> {
        Arc::new(Self {
            world: world.to_owned(),
            member: *member.as_bytes(),
            active: AtomicBool::new(true),
        })
    }

    fn revoke(&self) {
        self.active.store(false, Ordering::SeqCst);
    }
}

impl WorldAccess for ToggleAccess {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        world == self.world
            && self.active.load(Ordering::SeqCst)
            && requester.as_bytes() == &self.member
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug)]
struct ToggleBlocks {
    blocked_peer: [u8; 32],
    blocked_topic: Vec<u8>,
    peer_on: AtomicBool,
    topic_on: AtomicBool,
}

impl ToggleBlocks {
    fn new(peer: EndpointId, topic: &[u8]) -> Arc<Self> {
        Arc::new(Self {
            blocked_peer: *peer.as_bytes(),
            blocked_topic: topic.to_vec(),
            peer_on: AtomicBool::new(false),
            topic_on: AtomicBool::new(false),
        })
    }

    fn set_peer_blocked(&self, blocked: bool) {
        self.peer_on.store(blocked, Ordering::SeqCst);
    }

    fn set_topic_blocked(&self, blocked: bool) {
        self.topic_on.store(blocked, Ordering::SeqCst);
    }
}

impl BlockList for ToggleBlocks {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        match kind {
            BlockKind::PeerKey => self.peer_on.load(Ordering::SeqCst) && value == self.blocked_peer,
            BlockKind::TopicTag => {
                self.topic_on.load(Ordering::SeqCst) && value == self.blocked_topic.as_slice()
            }
            BlockKind::Ip => false,
        }
    }
}

#[test]
fn pull_gate_enforces_open_and_members_policies_with_live_revocation() {
    let member = peer_id(7);
    let guest = peer_id(8);
    let access = ToggleAccess::new("fleet-world", member);

    let open_gate = PullGate::new(PullPolicy::Open, "fleet-world", Arc::clone(&access));
    assert_eq!(open_gate.world(), "fleet-world");
    assert_eq!(open_gate.policy(), PullPolicy::Open);
    assert!(!open_gate.has_blocks());
    assert!(open_gate.admits(&member));
    assert!(open_gate.admits(&guest));

    let members_gate = PullGate::new(PullPolicy::Members, "fleet-world", Arc::clone(&access));
    assert!(members_gate.admits(&member));
    assert!(!members_gate.admits(&guest));

    // Immediate revocation takes effect without rebuilding PullGate.
    access.revoke();
    assert!(!members_gate.admits(&member));

    let refused = PullRefused("fleet-world".to_owned());
    assert_eq!(refused.world(), "fleet-world");
}

#[test]
fn pull_gate_blocklist_checks_peer_and_topic_tags_live() {
    let peer_a = peer_id(21);
    let peer_b = peer_id(22);
    let access = ToggleAccess::new("ops-world", peer_a);
    let blocks = ToggleBlocks::new(peer_a, b"ops-world");

    let gate = PullGate::new(PullPolicy::Open, "ops-world", Arc::clone(&access))
        .with_blocks(Arc::clone(&blocks) as Arc<dyn BlockList>);

    assert!(gate.has_blocks());
    assert!(!gate.world_blocked());
    assert_eq!(gate.peer_lookup(&peer_a), Some(BlockLookup::Unblocked));
    assert_eq!(
        gate.topic_tag_lookup(b"ops-world"),
        Some(BlockLookup::Unblocked)
    );
    assert!(gate.admits(&peer_a));
    assert!(gate.admits(&peer_b));

    // Blocking peer_a refuses only peer_a.
    blocks.set_peer_blocked(true);
    assert!(gate.peer_blocked(&peer_a));
    assert_eq!(gate.peer_lookup(&peer_a), Some(BlockLookup::Blocked));
    assert!(!gate.admits(&peer_a));
    assert!(gate.admits(&peer_b));

    // Unblocking peer_a restores admission; blocking topic tag blocks the world topic.
    blocks.set_peer_blocked(false);
    assert!(gate.admits(&peer_a));

    blocks.set_topic_blocked(true);
    assert!(gate.topic_tag_blocked(b"ops-world"));
    assert_eq!(
        gate.topic_tag_lookup(b"ops-world"),
        Some(BlockLookup::Blocked)
    );
}
