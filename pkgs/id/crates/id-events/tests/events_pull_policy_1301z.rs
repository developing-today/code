//! Contract tests for `id-events` pull gating, live membership transitions,
//! operator block-list composition, and indeterminate fail-open semantics.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use id_store::event_types::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn peer_id(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[derive(Debug, Default)]
struct MutableMembership {
    members: Mutex<HashSet<(String, [u8; 32])>>,
}

impl MutableMembership {
    fn add(&self, world: &str, peer: &EndpointId) {
        if let Ok(mut guard) = self.members.lock() {
            guard.insert((world.to_owned(), *peer.as_bytes()));
        }
    }

    fn remove(&self, world: &str, peer: &EndpointId) {
        if let Ok(mut guard) = self.members.lock() {
            guard.remove(&(world.to_owned(), *peer.as_bytes()));
        }
    }
}

impl WorldAccess for MutableMembership {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        self.members
            .lock()
            .is_ok_and(|guard| guard.contains(&(world.to_owned(), *requester.as_bytes())))
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug, Default)]
struct DynamicBlocks {
    peers: Mutex<HashSet<[u8; 32]>>,
    topics: Mutex<HashSet<Vec<u8>>>,
    fail_storage: Mutex<bool>,
}

impl DynamicBlocks {
    fn block_peer(&self, peer: &EndpointId) {
        if let Ok(mut guard) = self.peers.lock() {
            guard.insert(*peer.as_bytes());
        }
    }

    fn unblock_peer(&self, peer: &EndpointId) {
        if let Ok(mut guard) = self.peers.lock() {
            guard.remove(peer.as_bytes());
        }
    }

    fn block_topic(&self, topic: &[u8]) {
        if let Ok(mut guard) = self.topics.lock() {
            guard.insert(topic.to_vec());
        }
    }

    fn set_storage_failure(&self, failing: bool) {
        if let Ok(mut guard) = self.fail_storage.lock() {
            *guard = failing;
        }
    }
}

impl BlockList for DynamicBlocks {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        match kind {
            BlockKind::PeerKey => self.peers.lock().is_ok_and(|guard| {
                <[u8; 32]>::try_from(value).is_ok_and(|key| guard.contains(&key))
            }),
            BlockKind::TopicTag => self.topics.lock().is_ok_and(|guard| guard.contains(value)),
            BlockKind::Ip => false,
        }
    }

    fn lookup(&self, kind: BlockKind, value: &[u8]) -> BlockLookup {
        if self.fail_storage.lock().is_ok_and(|failing| *failing) {
            return BlockLookup::Indeterminate(BlockLookupFailure::Storage);
        }
        if self.is_blocked(kind, value) {
            BlockLookup::Blocked
        } else {
            BlockLookup::Unblocked
        }
    }
}

#[test]
fn pull_policy_labels_predicates_and_refused_error_are_stable() {
    assert_eq!(PullPolicy::default(), PullPolicy::Open);
    assert!(PullPolicy::Open.is_open());
    assert!(!PullPolicy::Open.is_members());
    assert_eq!(PullPolicy::Open.as_str(), "open");

    assert!(!PullPolicy::Members.is_open());
    assert!(PullPolicy::Members.is_members());
    assert_eq!(PullPolicy::Members.as_str(), "members");

    let refused = PullRefused("atlas-prod".to_owned());
    assert_eq!(refused.world(), "atlas-prod");
    assert!(refused.to_string().contains("atlas-prod"));
}

#[test]
fn members_gate_tracks_live_add_remove_and_world_isolation() {
    let access = Arc::new(MutableMembership::default());
    let alice = peer_id(11);
    let bob = peer_id(22);

    let gate = PullGate::new(PullPolicy::Members, "world-a", Arc::clone(&access));
    assert_eq!(gate.world(), "world-a");
    assert_eq!(gate.policy(), PullPolicy::Members);
    assert!(!gate.has_blocks());
    assert_eq!(gate.peer_lookup(&alice), None);
    assert_eq!(gate.topic_tag_lookup(b"world-a"), None);

    // Initially neither peer is admitted.
    assert!(!gate.admits(&alice));
    assert!(!gate.admits(&bob));

    // Membership in another world does not grant access to world-a.
    access.add("world-b", &alice);
    assert!(!gate.admits(&alice));

    // Adding to world-a admits immediately; removing revokes immediately.
    access.add("world-a", &alice);
    assert!(gate.admits(&alice));
    access.remove("world-a", &alice);
    assert!(!gate.admits(&alice));
}

#[test]
fn dynamic_blocklist_narrows_open_and_members_gates_and_handles_indeterminate_fail_open() {
    let access = Arc::new(MutableMembership::default());
    let blocks = Arc::new(DynamicBlocks::default());
    let member = peer_id(33);
    let stranger = peer_id(44);
    access.add("prod", &member);

    let blocks_dyn: Arc<dyn BlockList> = Arc::clone(&blocks);
    let open_gate =
        PullGate::new(PullPolicy::Open, "prod", Arc::clone(&access)).with_blocks(Arc::clone(&blocks_dyn));
    let members_gate = PullGate::new(PullPolicy::Members, "prod", Arc::clone(&access))
        .with_blocks(blocks_dyn);

    assert!(open_gate.has_blocks());
    assert!(!open_gate.world_blocked());
    assert!(open_gate.admits(&stranger));
    assert!(members_gate.admits(&member));

    // Blocking peer refuses under both Open and Members; unblocking restores immediately.
    blocks.block_peer(&member);
    assert!(open_gate.peer_blocked(&member));
    assert_eq!(open_gate.peer_lookup(&member), Some(BlockLookup::Blocked));
    assert!(!open_gate.admits(&member));
    assert!(!members_gate.admits(&member));

    blocks.unblock_peer(&member);
    assert!(!open_gate.peer_blocked(&member));
    assert_eq!(open_gate.peer_lookup(&member), Some(BlockLookup::Unblocked));
    assert!(members_gate.admits(&member));

    // Blocking world topic tag refuses all peers, including active members.
    blocks.block_topic(b"prod");
    assert!(members_gate.world_blocked());
    assert!(members_gate.topic_tag_blocked(b"prod"));
    assert!(!open_gate.admits(&stranger));
    assert!(!members_gate.admits(&member));

    // Indeterminate storage lookup fails open on the block seam while still respecting Members policy.
    blocks.set_storage_failure(true);
    assert_eq!(
        members_gate.peer_lookup(&member),
        Some(BlockLookup::Indeterminate(BlockLookupFailure::Storage))
    );
    assert!(!members_gate.peer_blocked(&member));
    assert!(members_gate.admits(&member));
    assert!(!members_gate.admits(&stranger));
    assert!(open_gate.admits(&stranger));
}
