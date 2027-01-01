//! Defensive offline-replay verification tests for `/id-range-sync/1` pull-gate
//! and session timeout invariants (`id_events::event_sync`, Refs #5119).
//!
//! Covers fail-closed `PullPolicy::Members` refusal when the local event store
//! has no world membership source (`NoWorlds`), `PullPolicy::Open` parity with
//! `open_gate()`, and positive ordering invariants across `CLOSE_WAIT`,
//! `SYNC_INTERVAL`, and `SESSION_DEADLINE`.
//!
//! ## ABI.md Boundary Note
//! Offline replay event-sync integration guards in `id-events` operate purely in Rust without exporting or consuming `roc_fx_*` / `roc_alloc` FFI symbols.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `6dab0209f153d4d6e52760216f618251ede3eb76` (Refs #20792, Refs #20785).

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::time::Duration;

use id_events::event_sync::{CLOSE_WAIT, SESSION_DEADLINE, SYNC_INTERVAL, gate, open_gate};
use id_events::pull_policy::PullPolicy;
use iroh_base::SecretKey;

#[test]
fn members_pull_gate_fails_closed_for_every_peer_without_world_membership() {
    let members_gate = gate(PullPolicy::Members);
    assert_eq!(members_gate.policy(), PullPolicy::Members);
    assert_eq!(members_gate.world(), "local-events");

    for seed in [1u8, 2, 42, 255] {
        let peer = SecretKey::from_bytes(&[seed; 32]).public();
        assert!(
            !members_gate.admits(&peer),
            "Members policy without a world membership source must fail closed for peer seed {seed}"
        );
    }
}

#[test]
fn open_pull_gate_admits_peers_and_matches_default_open_gate() {
    let explicit_open = gate(PullPolicy::Open);
    let default_open = open_gate();

    assert_eq!(explicit_open.policy(), PullPolicy::Open);
    assert_eq!(default_open.policy(), PullPolicy::Open);
    assert_eq!(explicit_open.world(), default_open.world());
    assert_eq!(default_open.world(), "local-events");

    let peer = SecretKey::from_bytes(&[9u8; 32]).public();
    assert!(explicit_open.admits(&peer));
    assert!(default_open.admits(&peer));
}

#[test]
fn event_sync_timeout_constants_maintain_positive_ordering_bounds() {
    assert!(CLOSE_WAIT > Duration::ZERO);
    assert!(SYNC_INTERVAL > CLOSE_WAIT);
    assert!(SESSION_DEADLINE >= SYNC_INTERVAL);
}
