//! Concurrency, live block-list composition, and multi-world isolation tests for
//! `id_events::pull_policy` (`PullPolicy`, `PullGate`, `PullRefused`).
//!
//! Covers hot-path `PullPolicy::Open` membership short-circuiting across cloned gates,
//! mixed `BlockLookup::Indeterminate` + definite `BlockLookup::Blocked` precedence,
//! live block toggles without rebuilding gates, and concurrent membership revocation
//! across isolated worlds (Refs #2245, #8750, #4405).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::thread;

use id_core::block_list::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};
use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

#[derive(Debug)]
struct CountingWorldAccess {
    world: String,
    member: EndpointId,
    admitted: AtomicBool,
    checks: AtomicUsize,
}

impl CountingWorldAccess {
    fn new(world: &str, member: EndpointId, admitted: bool) -> Self {
        Self {
            world: world.to_owned(),
            member,
            admitted: AtomicBool::new(admitted),
            checks: AtomicUsize::new(0),
        }
    }

    fn check_count(&self) -> usize {
        self.checks.load(Ordering::SeqCst)
    }

    fn set_admitted(&self, value: bool) {
        self.admitted.store(value, Ordering::SeqCst);
    }
}

impl WorldAccess for CountingWorldAccess {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        self.checks.fetch_add(1, Ordering::SeqCst);
        world == self.world
            && *requester == self.member
            && self.admitted.load(Ordering::SeqCst)
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        Vec::new()
    }
}

const MODE_UNBLOCKED: u8 = 0;
const MODE_BLOCKED: u8 = 1;
const MODE_INDETERMINATE_STORAGE: u8 = 2;
const MODE_INDETERMINATE_UNAVAILABLE: u8 = 3;

#[derive(Debug)]
struct LiveBlockList {
    peer_mode: AtomicU8,
    topic_mode: AtomicU8,
}

impl LiveBlockList {
    fn new(peer_mode: u8, topic_mode: u8) -> Self {
        Self {
            peer_mode: AtomicU8::new(peer_mode),
            topic_mode: AtomicU8::new(topic_mode),
        }
    }

    fn decode(mode: u8) -> BlockLookup {
        match mode {
            MODE_BLOCKED => BlockLookup::Blocked,
            MODE_INDETERMINATE_STORAGE => BlockLookup::Indeterminate(BlockLookupFailure::Storage),
            MODE_INDETERMINATE_UNAVAILABLE => {
                BlockLookup::Indeterminate(BlockLookupFailure::Unavailable)
            }
            _ => BlockLookup::Unblocked,
        }
    }
}

impl BlockList for LiveBlockList {
    fn is_blocked(&self, kind: BlockKind, key: &[u8]) -> bool {
        matches!(self.lookup(kind, key), BlockLookup::Blocked)
    }

    fn lookup(&self, kind: BlockKind, _key: &[u8]) -> BlockLookup {
        match kind {
            BlockKind::PeerKey => Self::decode(self.peer_mode.load(Ordering::SeqCst)),
            BlockKind::TopicTag => Self::decode(self.topic_mode.load(Ordering::SeqCst)),
            _ => BlockLookup::Unblocked,
        }
    }
}

#[test]
fn open_policy_short_circuits_membership_checks_under_concurrent_clones() {
    let peer = SecretKey::from_bytes(&[0x51_u8; 32]).public();
    let outsider = SecretKey::from_bytes(&[0x52_u8; 32]).public();
    let access = Arc::new(CountingWorldAccess::new("cloud-open", peer, false));
    let gate = PullGate::new(PullPolicy::Open, "cloud-open", Arc::clone(&access));

    assert_eq!(gate.policy(), PullPolicy::Open);
    assert!(gate.policy().is_open());
    assert!(!gate.policy().is_members());
    assert_eq!(gate.policy().as_str(), "open");

    let mut handles = Vec::new();
    for _ in 0..4 {
        let cloned_gate = gate.clone();
        handles.push(thread::spawn(move || {
            for _ in 0..32 {
                assert!(cloned_gate.admits(&peer));
                assert!(cloned_gate.admits(&outsider));
            }
        }));
    }

    for handle in handles {
        assert!(handle.join().is_ok());
    }

    // Open policy must never touch WorldAccess on the hot serving path.
    assert_eq!(access.check_count(), 0);
}

#[test]
fn definite_block_beats_indeterminate_lookup_and_live_toggles_apply_immediately() {
    let member = SecretKey::from_bytes(&[0x61_u8; 32]).public();
    let access = Arc::new(CountingWorldAccess::new("cloud-mixed", member, true));
    let blocks = Arc::new(LiveBlockList::new(
        MODE_INDETERMINATE_STORAGE,
        MODE_BLOCKED,
    ));
    let gate = PullGate::new(PullPolicy::Members, "cloud-mixed", Arc::clone(&access))
        .with_blocks(Arc::clone(&blocks));

    assert!(gate.has_blocks());
    assert!(!gate.peer_blocked(&member));
    assert!(gate.world_blocked());
    assert_eq!(
        gate.peer_lookup(&member),
        Some(BlockLookup::Indeterminate(BlockLookupFailure::Storage))
    );
    assert_eq!(
        gate.topic_tag_lookup(b"cloud-mixed"),
        Some(BlockLookup::Blocked)
    );
    // Definite topic block refuses even when peer lookup is indeterminate.
    assert!(!gate.admits(&member));

    // Flip: peer definitely blocked while topic lookup is indeterminate -> still refused.
    blocks.peer_mode.store(MODE_BLOCKED, Ordering::SeqCst);
    blocks
        .topic_mode
        .store(MODE_INDETERMINATE_UNAVAILABLE, Ordering::SeqCst);
    assert!(gate.peer_blocked(&member));
    assert!(!gate.world_blocked());
    assert!(!gate.admits(&member));

    // Clear peer block to unblocked while topic remains indeterminate -> fail-open admits member.
    blocks.peer_mode.store(MODE_UNBLOCKED, Ordering::SeqCst);
    assert!(!gate.peer_blocked(&member));
    assert!(gate.admits(&member));
    assert!(access.check_count() >= 1);
}

#[test]
fn concurrent_membership_revocation_isolates_worlds_and_formats_diagnostics() {
    let member = SecretKey::from_bytes(&[0x71_u8; 32]).public();
    let alpha_access = Arc::new(CountingWorldAccess::new("alpha-world", member, true));
    let beta_access = Arc::new(CountingWorldAccess::new("beta-world", member, true));

    let alpha_gate = PullGate::new(PullPolicy::Members, "alpha-world", Arc::clone(&alpha_access));
    let beta_gate = PullGate::new(PullPolicy::Members, "beta-world", Arc::clone(&beta_access));

    assert!(alpha_gate.admits(&member));
    assert!(beta_gate.admits(&member));

    // Revoke membership on alpha while concurrent readers check beta.
    alpha_access.set_admitted(false);

    let mut handles = Vec::new();
    for _ in 0..4 {
        let a = alpha_gate.clone();
        let b = beta_gate.clone();
        handles.push(thread::spawn(move || {
            for _ in 0..24 {
                assert!(!a.admits(&member));
                assert!(b.admits(&member));
            }
        }));
    }

    for handle in handles {
        assert!(handle.join().is_ok());
    }

    let debug_text = format!("{alpha_gate:?}");
    assert!(debug_text.contains("PullGate"));
    assert!(debug_text.contains("alpha-world"));

    let refused_a = PullRefused("alpha-world".to_owned());
    let refused_b = PullRefused("beta-world".to_owned());
    assert_eq!(refused_a.world(), "alpha-world");
    assert_ne!(refused_a, refused_b);
    assert!(refused_a.to_string().contains("alpha-world"));
}
