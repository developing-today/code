#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
// ABI.md drift audit (Run 84): pure Rust contract test for id_store::policy::History
// serde round-trip; exposes no FFI/ABI symbols or host shims and introduces no drift
// against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
// or pkgs/id/examples/roc-stdio/platform.roc.

use id_store::policy::History;

#[test]
fn history_policy_default_and_serde_roundtrip() {
    assert_eq!(History::default(), History::Full);

    let variants = [
        History::Full,
        History::Recent(25),
        History::FromJoin,
        History::Causal,
    ];
    for variant in variants {
        let json = serde_json::to_string(&variant).unwrap();
        let decoded: History = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, variant);
    }
}
