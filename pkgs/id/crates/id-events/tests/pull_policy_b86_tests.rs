//! ABI.md drift-audit note (Run 132, 2026-12-27T17:04:52Z, Refs #20792, Refs #20785).
//! Audited against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
//! and Roc platform bindings (roc-world, roc-web-wasm, roc-stdio).
//! Scope: pure safe Rust pull-policy integration tests (PullGate, PullPolicy, PullRefused,
//! WorldAccess); zero unsafe blocks, zero FFI exports, and zero Roc host ABI shims.
//! Drift status: none observed at base commit ad69a0aea6fd949e6f1a92066b71919f75602450.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_events::pull_policy::{PullGate, PullPolicy, PullRefused};
use id_events::world_access::WorldAccess;
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

struct StaticWorld {
    allowed_world: String,
    member: EndpointId,
}

impl WorldAccess for StaticWorld {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        world == self.allowed_world && *requester == self.member
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        vec![self.allowed_world.clone()]
    }
}

fn peer(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn open_policy_admits_any_peer_and_members_policy_checks_world_access() {
    let member = peer(1);
    let outsider = peer(2);
    let access = StaticWorld {
        allowed_world: "docs".to_owned(),
        member,
    };

    assert!(PullPolicy::Open.admits(&access, "docs", &outsider));
    assert!(PullPolicy::Members.admits(&access, "docs", &member));
    assert!(!PullPolicy::Members.admits(&access, "docs", &outsider));
    assert!(!PullPolicy::Members.admits(&access, "other", &member));
}

#[test]
fn pull_gate_without_blocklist_delegates_to_policy_and_exposes_world() {
    let member = peer(3);
    let outsider = peer(4);
    let access = Arc::new(StaticWorld {
        allowed_world: "notes".to_owned(),
        member,
    });

    let gate = PullGate::new(PullPolicy::Members, "notes", access);
    assert_eq!(gate.world(), "notes");
    assert!(!gate.peer_blocked(&member));
    assert!(gate.peer_lookup(&member).is_none());
    assert!(!gate.topic_tag_blocked(b"topic-1"));
    assert!(gate.topic_tag_lookup(b"topic-1").is_none());
    assert!(gate.admits(&member));
    assert!(!gate.admits(&outsider));
}

#[test]
fn pull_refused_preserves_reason_message() {
    let refused = PullRefused("membership required".to_owned());
    assert_eq!(refused.0, "membership required");
}
