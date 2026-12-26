#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use id_events::pull_policy::{PullGate, PullPolicy};
use id_events::world_access::WorldAccess;
use id_store::event_types::{BlockKind, BlockList, BlockLookup};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn peer_id(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[derive(Debug, Default)]
struct DynamicMembers {
    world: String,
    members: Mutex<HashSet<[u8; 32]>>,
}

impl DynamicMembers {
    fn new(world: &str, initial: &[EndpointId]) -> Arc<Self> {
        let mut set = HashSet::new();
        for id in initial {
            set.insert(*id.as_bytes());
        }
        Arc::new(Self {
            world: world.to_owned(),
            members: Mutex::new(set),
        })
    }

    fn remove(&self, peer: &EndpointId) {
        self.members.lock().unwrap().remove(peer.as_bytes());
    }
}

impl WorldAccess for DynamicMembers {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        world == self.world && self.members.lock().unwrap().contains(requester.as_bytes())
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug, Default)]
struct DynamicBlockList {
    blocked_peers: Mutex<HashSet<[u8; 32]>>,
    blocked_topics: Mutex<HashSet<Vec<u8>>>,
}

impl DynamicBlockList {
    fn block_peer(&self, peer: &EndpointId) {
        self.blocked_peers.lock().unwrap().insert(*peer.as_bytes());
    }

    fn block_topic(&self, topic: &str) {
        self.blocked_topics
            .lock()
            .unwrap()
            .insert(topic.as_bytes().to_vec());
    }
}

impl BlockList for DynamicBlockList {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        match kind {
            BlockKind::PeerKey => <[u8; 32]>::try_from(value)
                .is_ok_and(|key| self.blocked_peers.lock().unwrap().contains(&key)),
            BlockKind::TopicTag => self.blocked_topics.lock().unwrap().contains(value),
            BlockKind::Ip => false,
        }
    }
}

#[test]
fn pull_policy_predicates_and_members_live_revocation() {
    assert!(PullPolicy::Open.is_open());
    assert!(!PullPolicy::Open.is_members());
    assert_eq!(PullPolicy::Open.as_str(), "open");

    assert!(PullPolicy::Members.is_members());
    assert!(!PullPolicy::Members.is_open());
    assert_eq!(PullPolicy::Members.as_str(), "members");

    let member = peer_id(1);
    let outsider = peer_id(2);
    let access = DynamicMembers::new("docs", &[member]);

    let open_gate = PullGate::new(PullPolicy::Open, "docs", Arc::clone(&access));
    assert!(open_gate.admits(&member));
    assert!(open_gate.admits(&outsider));
    assert!(!open_gate.has_blocks());

    let members_gate = PullGate::new(PullPolicy::Members, "docs", Arc::clone(&access));
    assert_eq!(members_gate.world(), "docs");
    assert_eq!(members_gate.policy(), PullPolicy::Members);
    assert!(members_gate.admits(&member));
    assert!(!members_gate.admits(&outsider));

    // Removing the member takes effect on the very next check.
    access.remove(&member);
    assert!(!members_gate.admits(&member));
}

#[test]
fn operator_block_list_narrows_open_and_members_gates_live() {
    let peer_a = peer_id(10);
    let peer_b = peer_id(11);
    let access = DynamicMembers::new("alpha-world", &[peer_a, peer_b]);
    let blocks = Arc::new(DynamicBlockList::default());

    let gate = PullGate::new(PullPolicy::Open, "alpha-world", Arc::clone(&access))
        .with_blocks(Arc::clone(&blocks) as Arc<dyn BlockList>);

    assert!(gate.has_blocks());
    assert!(gate.admits(&peer_a));
    assert!(gate.admits(&peer_b));
    assert_eq!(gate.peer_lookup(&peer_a), Some(BlockLookup::NotBlocked));

    // Blocking a peer by key refuses that peer even under Open policy.
    blocks.block_peer(&peer_a);
    assert!(gate.peer_blocked(&peer_a));
    assert_eq!(gate.peer_lookup(&peer_a), Some(BlockLookup::Blocked));
    assert!(!gate.admits(&peer_a));
    assert!(gate.admits(&peer_b));

    // Blocking the world's topic tag refuses every peer.
    blocks.block_topic("alpha-world");
    assert!(gate.world_blocked());
    assert!(!gate.admits(&peer_b));
}
