#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! # ABI.md Drift Audit (`2027-01-01T01:09:59Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `5089b6950d39ebe8d43377838caf2152deb1e973`.
//!
//! - **Surface**: Pure Rust `id-worlds` contract test for `program_gallery_operator` signed
//!   collections and operator overlays; defines no `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or
//!   `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest ABI surface is touched.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_operator::{
    OperatorData, OperatorOverlay, SignedCollection, check_author_key,
};
use id_worlds::world_session::encode_hex;

#[test]
fn signed_collection_and_operator_overlay_persist_roundtrip() {
    let op = SigningKey::from_bytes(&[12; 32]);
    let op_hex = encode_hex(&op.verifying_key().to_bytes());
    check_author_key(&op_hex).unwrap();
    assert!(check_author_key("short").is_err());

    let item = ProgramIdentity {
        author: op_hex.clone(),
        name: "chess".to_owned(),
        version: 1,
        content_hash: "c".repeat(64),
    };
    let signed =
        SignedCollection::sign("featured", "Featured Picks", 1, vec![item.clone()], &op).unwrap();
    let verified = signed.verify().unwrap();
    assert_eq!(verified.name, "featured");
    assert_eq!(verified.items, vec![item]);

    let dir = tempfile::tempdir().unwrap();
    let mut data = OperatorData::default();
    assert!(data.insert_collection(signed.clone()).unwrap());
    OperatorData::save_collection(dir.path(), &signed).unwrap();

    let mut overlay = OperatorOverlay::default();
    overlay
        .authors
        .insert(op_hex, vec!["staff-pick".to_owned()]);
    overlay.check().unwrap();
    OperatorData::save_overlay(dir.path(), &overlay).unwrap();

    let loaded = OperatorData::load(dir.path()).unwrap();
    assert_eq!(loaded.collections.len(), 1);
    assert_eq!(loaded.overlay, overlay);
}
