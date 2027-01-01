#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! ABI.md drift audit (Run 20270101-111755, base 69063b8b2f45):
//! Pure Rust `id-bevy-bridge` integration test for `HostedWorldFixture`
//! and `AppendGate`; no `extern "C"`, `#[no_mangle]`, or Roc host/WASM
//! linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

use id_bevy_bridge::fixture::{HostedWorldFixture, JournalDelta, static_fixture};
use id_bevy_bridge::intent::{AppendGate, GateVerdict, Intent, Proposal};
use serde_json::json;

#[test]
fn hosted_world_fixture_tracks_journal_head_and_enforces_denied_predicates() {
    let sample = static_fixture();
    assert!(!sample.is_empty());

    let fixture = HostedWorldFixture::new();
    assert_eq!(fixture.head(), None);

    let pos = fixture.append(vec![JournalDelta::Upsert {
        position: 1,
        id: "ent-1".to_owned(),
        values: vec![("world:name".to_owned(), json!("Alpha"))],
    }]);
    assert_eq!(pos, 1);
    assert_eq!(fixture.head(), Some(1));
    assert_eq!(fixture.journal().len(), 1);

    fixture.deny_predicate("world:forbidden");
    let intent = Intent {
        intent_id: 1,
        based_on: Some(1),
        proposal: Proposal::Upsert {
            id: "ent-1".to_owned(),
            values: vec![("world:forbidden".to_owned(), json!("blocked"))],
        },
    };
    let verdict = fixture.submit(&intent.to_input_frame());
    assert!(matches!(verdict, GateVerdict::Rejected { .. }));
}
