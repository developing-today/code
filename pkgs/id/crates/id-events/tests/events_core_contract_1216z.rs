//! Sync-gating pull policy and live membership/block-list enforcement tests
//! for `id_events` (Refs #4405).

use std::collections::BTreeSet;
use std::sync::{Arc, RwLock};

use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use id_store::event_types::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

struct DynamicAccess {
    members: RwLock<BTreeSet<(String, EndpointId)>>,
}

impl DynamicAccess {
    fn new() -> Self {
        Self {
            members: RwLock::new(BTreeSet::new()),
        }
    }

    fn add_member(&self, world: &str, peer: EndpointId) -> Result<(), String> {
        let mut guard = self
            .members
            .write()
            .map_err(|_| "members write lock poisoned".to_owned())?;
        guard.insert((world.to_owned(), peer));
        Ok(())
    }

    fn remove_member(&self, world: &str, peer: EndpointId) -> Result<(), String> {
        let mut guard = self
            .members
            .write()
            .map_err(|_| "members write lock poisoned".to_owned())?;
        guard.remove(&(world.to_owned(), peer));
        Ok(())
    }
}

impl WorldAccess for DynamicAccess {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        self.members
            .read()
            .map(|guard| guard.contains(&(world.to_owned(), *requester)))
            .unwrap_or(false)
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug)]
struct StubBlocks {
    blocked_peer: Option<[u8; 32]>,
    blocked_topic: Option<Vec<u8>>,
    indeterminate: bool,
}

impl BlockList for StubBlocks {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        // The bool seam fails open: an indeterminate lookup is not a block.
        if self.indeterminate {
            return false;
        }
        match kind {
            BlockKind::PeerKey => self
                .blocked_peer
                .as_ref()
                .is_some_and(|peer| peer.as_slice() == value),
            BlockKind::TopicTag => self.blocked_topic.as_deref() == Some(value),
            BlockKind::Ip => false,
        }
    }


    fn peer_lookup(&self, peer_bytes: &[u8; 32]) -> BlockLookup {
        if self.indeterminate {
            return BlockLookup::Indeterminate(BlockLookupFailure::Storage);
        }
        if self.blocked_peer.as_ref() == Some(peer_bytes) {
            BlockLookup::Blocked
        } else {
            BlockLookup::Unblocked
        }
    }

    fn topic_tag_lookup(&self, tag: &[u8]) -> BlockLookup {
        if self.indeterminate {
            return BlockLookup::Indeterminate(BlockLookupFailure::Storage);
        }
        if self.blocked_topic.as_deref() == Some(tag) {
            BlockLookup::Blocked
        } else {
            BlockLookup::Unblocked
        }
    }
}

fn peer(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn pull_policy_open_and_members_reflect_live_membership_changes() -> Result<(), String> {
    let access = Arc::new(DynamicAccess::new());
    let alice = peer(1);
    let bob = peer(2);

    if !PullPolicy::default().is_open()
        || PullPolicy::Open.as_str() != "open"
        || !PullPolicy::Members.is_members()
        || PullPolicy::Members.as_str() != "members"
    {
        return Err("PullPolicy labels or default drifted".to_owned());
    }

    let open_gate = PullGate::new(PullPolicy::Open, "world-alpha", Arc::clone(&access));
    let members_gate = PullGate::new(PullPolicy::Members, "world-alpha", Arc::clone(&access));

    if open_gate.world() != "world-alpha"
        || open_gate.policy() != PullPolicy::Open
        || open_gate.has_blocks()
    {
        return Err("PullGate accessors mismatch".to_owned());
    }

    if !open_gate.admits(&alice) || !open_gate.admits(&bob) {
        return Err("Open policy must admit any unblocked peer".to_owned());
    }
    if members_gate.admits(&alice) || members_gate.admits(&bob) {
        return Err("Members policy must refuse non-members".to_owned());
    }

    access.add_member("world-alpha", alice)?;
    if !members_gate.admits(&alice) || members_gate.admits(&bob) {
        return Err("Members policy must admit newly added member only".to_owned());
    }

    access.remove_member("world-alpha", alice)?;
    if members_gate.admits(&alice) {
        return Err("Members policy must refuse removed member on next check".to_owned());
    }

    let refused = PullRefused("world-alpha".to_owned());
    if !refused.to_string().contains("world-alpha") {
        return Err("PullRefused display message must include world name".to_owned());
    }
    Ok(())
}

#[test]
fn pull_gate_block_list_narrows_open_policy_and_fails_open_on_indeterminate() -> Result<(), String> {
    let access = Arc::new(DynamicAccess::new());
    let alice = peer(10);
    let bob = peer(11);
    access.add_member("world-beta", alice)?;

    let blocks = Arc::new(StubBlocks {
        blocked_peer: Some(*alice.as_bytes()),
        blocked_topic: None,
        indeterminate: false,
    });
    let gate = PullGate::new(PullPolicy::Open, "world-beta", Arc::clone(&access))
        .with_blocks(blocks);

    if !gate.has_blocks() || !gate.peer_blocked(&alice) || gate.peer_blocked(&bob) {
        return Err("peer_blocked must identify blocked peer".to_owned());
    }
    if gate.admits(&alice) || !gate.admits(&bob) {
        return Err("blocked peer must be refused even under Open policy".to_owned());
    }

    let topic_blocks = Arc::new(StubBlocks {
        blocked_peer: None,
        blocked_topic: Some(b"world-beta".to_vec()),
        indeterminate: false,
    });
    let topic_gate = PullGate::new(PullPolicy::Open, "world-beta", Arc::clone(&access))
        .with_blocks(topic_blocks);
    if !topic_gate.world_blocked() || topic_gate.admits(&bob) {
        return Err("blocked world topic must refuse all peers".to_owned());
    }

    let indet_blocks = Arc::new(StubBlocks {
        blocked_peer: None,
        blocked_topic: None,
        indeterminate: true,
    });
    let indet_gate = PullGate::new(PullPolicy::Open, "world-beta", access)
        .with_blocks(indet_blocks);
    if !matches!(indet_gate.peer_lookup(&bob), Some(BlockLookup::Indeterminate(_))) {
        return Err(format!(
            "peer_lookup must preserve Indeterminate result, got {:?}",
            indet_gate.peer_lookup(&bob)
        ));
    }
    if !indet_gate.admits(&bob) {
        return Err("PullGate must fail open on Indeterminate block lookup (#8750)".to_owned());
    }
    Ok(())
}
