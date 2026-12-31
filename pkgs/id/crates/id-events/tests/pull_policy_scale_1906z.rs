//! Scale, concurrency, and fail-open observability tests for `id-events`
//! `PullPolicy` and `PullGate` (Refs #4405, #2245, #8750).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use id_core::block_list::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};
use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

#[derive(Debug)]
struct CountingWorldAccess {
    world: String,
    member: EndpointId,
    is_member: AtomicBool,
    checks: AtomicUsize,
}

impl WorldAccess for CountingWorldAccess {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        self.checks.fetch_add(1, Ordering::SeqCst);
        world == self.world && *requester == self.member && self.is_member.load(Ordering::SeqCst)
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug)]
struct ScriptedBlocks {
    peer_lookup: BlockLookup,
    topic_lookup: BlockLookup,
}

impl BlockList for ScriptedBlocks {
    fn is_blocked(&self, kind: BlockKind, key: &[u8]) -> bool {
        matches!(self.lookup(kind, key), BlockLookup::Blocked)
    }

    fn lookup(&self, kind: BlockKind, _key: &[u8]) -> BlockLookup {
        match kind {
            BlockKind::PeerKey => self.peer_lookup,
            BlockKind::TopicTag => self.topic_lookup,
            _ => BlockLookup::Unblocked,
        }
    }
}

#[test]
fn open_policy_never_queries_membership_and_labels_stay_stable() {
    assert_eq!(PullPolicy::default(), PullPolicy::Open);
    assert!(PullPolicy::Open.is_open());
    assert!(!PullPolicy::Open.is_members());
    assert_eq!(PullPolicy::Open.as_str(), "open");

    assert!(!PullPolicy::Members.is_open());
    assert!(PullPolicy::Members.is_members());
    assert_eq!(PullPolicy::Members.as_str(), "members");

    let peer = SecretKey::from_bytes(&[0x10_u8; 32]).public();
    let access = Arc::new(CountingWorldAccess {
        world: "cloud-world".to_owned(),
        member: peer,
        is_member: AtomicBool::new(false),
        checks: AtomicUsize::new(0),
    });

    let open_gate = PullGate::new(PullPolicy::Open, "cloud-world", Arc::clone(&access));
    assert!(open_gate.admits(&peer));
    assert_eq!(access.checks.load(Ordering::SeqCst), 0);

    let members_gate = PullGate::new(PullPolicy::Members, "cloud-world", Arc::clone(&access));
    assert!(!members_gate.admits(&peer));
    assert_eq!(access.checks.load(Ordering::SeqCst), 1);

    access.is_member.store(true, Ordering::SeqCst);
    assert!(members_gate.admits(&peer));
    assert_eq!(access.checks.load(Ordering::SeqCst), 2);
}

#[test]
fn block_list_narrows_open_and_members_policies_and_preserves_indeterminate_fail_open() {
    let member = SecretKey::from_bytes(&[0x21_u8; 32]).public();
    let outsider = SecretKey::from_bytes(&[0x22_u8; 32]).public();
    let access = Arc::new(CountingWorldAccess {
        world: "tenant-prod".to_owned(),
        member,
        is_member: AtomicBool::new(true),
        checks: AtomicUsize::new(0),
    });

    // Definite peer block refuses even under Open policy and skips membership lookup.
    let peer_blocked_gate = PullGate::new(PullPolicy::Open, "tenant-prod", Arc::clone(&access))
        .with_blocks(Arc::new(ScriptedBlocks {
            peer_lookup: BlockLookup::Blocked,
            topic_lookup: BlockLookup::Unblocked,
        }));
    assert!(peer_blocked_gate.has_blocks());
    assert!(peer_blocked_gate.peer_blocked(&member));
    assert!(!peer_blocked_gate.world_blocked());
    assert!(!peer_blocked_gate.admits(&member));

    // Definite world topic-tag block refuses every peer.
    let world_blocked_gate =
        PullGate::new(PullPolicy::Members, "tenant-prod", Arc::clone(&access)).with_blocks(
            Arc::new(ScriptedBlocks {
                peer_lookup: BlockLookup::Unblocked,
                topic_lookup: BlockLookup::Blocked,
            }),
        );
    assert!(world_blocked_gate.world_blocked());
    assert!(world_blocked_gate.topic_tag_blocked(b"tenant-prod"));
    assert!(!world_blocked_gate.admits(&member));

    // Indeterminate block lookup (#8750) fails open for availability, while preserving
    // the typed lookup result on `peer_lookup` / `topic_tag_lookup` and still enforcing policy.
    let indeterminate = BlockLookup::Indeterminate(BlockLookupFailure::StorageError);
    let fail_open_gate = PullGate::new(PullPolicy::Members, "tenant-prod", Arc::clone(&access))
        .with_blocks(Arc::new(ScriptedBlocks {
            peer_lookup: indeterminate,
            topic_lookup: indeterminate,
        }));
    assert_eq!(fail_open_gate.peer_lookup(&member), Some(indeterminate));
    assert_eq!(
        fail_open_gate.topic_tag_lookup(b"tenant-prod"),
        Some(indeterminate)
    );
    assert!(!fail_open_gate.peer_blocked(&member));
    assert!(!fail_open_gate.world_blocked());
    assert!(fail_open_gate.admits(&member));
    assert!(!fail_open_gate.admits(&outsider));
}

#[test]
fn pull_refused_and_debug_format_surface_world_identity() {
    let refused = PullRefused("edge-region-us".to_owned());
    assert_eq!(refused.world(), "edge-region-us");
    let rendered = format!("{refused}");
    assert!(rendered.contains("edge-region-us"));

    let peer = SecretKey::from_bytes(&[0x33_u8; 32]).public();
    let access = Arc::new(CountingWorldAccess {
        world: "edge-region-us".to_owned(),
        member: peer,
        is_member: AtomicBool::new(true),
        checks: AtomicUsize::new(0),
    });
    let gate = PullGate::new(PullPolicy::Members, "edge-region-us", access);
    let dbg = format!("{gate:?}");
    assert!(dbg.contains("PullGate"));
    assert!(dbg.contains("edge-region-us"));
}
