//! ABI drift audit (`2026-12-26T04:04:50Z`): Rust-only `WorldCore` lifecycle test with no C FFI
//! exports or Roc host shims; verified free of drift against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.
//!
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{CapabilityBounds, WorldCore, WorldEventKind, WorldLimits, WorldScopes};

#[test]
fn world_core_issues_attenuates_sequences_and_revokes_tree() {
    let mut core = WorldCore::new("world-core-1", WorldLimits::default()).unwrap();
    assert_eq!(core.world_id(), "world-core-1");
    assert_eq!(core.current_sequence(), 0);

    let (owner, owner_tok) = core
        .issue_capability("alice", WorldScopes::ALL, CapabilityBounds::default())
        .unwrap();
    let (child, child_tok) = core
        .attenuate(
            &owner_tok,
            WorldScopes::JOIN.union(WorldScopes::CHAT),
            CapabilityBounds::default(),
            "bob",
        )
        .unwrap();

    let ev1 = core.chat(&owner_tok, "hello world").unwrap();
    assert_eq!(ev1.sequence, 1);
    assert_eq!(ev1.kind, WorldEventKind::Chat("hello world".to_owned()));

    let ev2 = core.input(&owner_tok, b"move-left").unwrap();
    assert_eq!(ev2.sequence, 2);

    let snap = core.snapshot(&child_tok).unwrap();
    assert_eq!(snap.current_sequence, 2);

    let page = core.events_after(&child_tok, 1).unwrap();
    assert!(!page.needs_snapshot);
    assert_eq!(page.events.len(), 1);

    let revoked = core.revoke_tree(owner.id);
    assert!(revoked.contains(&owner.id));
    assert!(revoked.contains(&child.id));
    assert!(core.chat(&child_tok, "after revoke").is_err());
}
