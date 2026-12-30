//! Custody oracle: verbatim wire names.
//!
//! Refs #10192
//!
//! ## ABI Boundary Note
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`: this integration test
//! verifies pure Rust `id_core::custody` wire-name constants only,
//! exports no C/WASM/Roc FFI symbols, and carries zero ABI drift.

use id_core::custody::CUSTODY_STATES;

#[test]
fn custody_wire_names_match_contract_verbatim() {
    let words: Vec<&str> = CUSTODY_STATES.iter().map(|s| s.as_wire()).collect();
    assert_eq!(words, ["saved", "pending", "accepted", "retained-until"]);
}
