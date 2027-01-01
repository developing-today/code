//! ## ABI.md Boundary Note
//! Append-list read pagination integration tests in `id-core` validate pure-Rust signed append-list behavior and do not touch Roc platform FFI bindings.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `3a42257d52938d89f62d5ef79c20d48e9a4a3d51` (Refs #20792, Refs #20785).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::{Signature, Signer as _, SigningKey};
use id_core::append_list::{AppendListServer, AttributeConfig, ContentHash};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sign_obj(sk: &SigningKey, data: &[u8]) -> (ContentHash, Signature) {
    let hash = ContentHash::of(data);
    let sig = sk.sign(&hash.0);
    (hash, sig)
}
#[test]
fn read_paginates_by_after_and_limit_and_hides_pending() {
    let owner = key(1);
    let guest = key(5);
    let mut srv = AppendListServer::new();
    srv.create_append_list(
        "log/items",
        owner.verifying_key(),
        &AttributeConfig::default(),
    )
    .unwrap();
    srv.open("log/items", &owner.verifying_key()).unwrap();

    for i in 0u8..5 {
        let data = [i];
        let (h, s) = sign_obj(&owner, &data);
        srv.submit("log/items", &data, &h, &owner.verifying_key(), &s)
            .unwrap();
    }
    let (hg, sg) = sign_obj(&guest, b"pending-item");
    srv.submit(
        "log/items",
        b"pending-item",
        &hg,
        &guest.verifying_key(),
        &sg,
    )
    .unwrap();

    let page = srv.read("log/items", Some(1), Some(2)).unwrap();
    let seqs: Vec<u64> = page.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, vec![2, 3]);

    assert_eq!(srv.read("log/items", Some(4), None).unwrap(), []);
    assert_eq!(srv.read("log/items", Some(999), None).unwrap(), []);
    assert_eq!(srv.read("log/items", None, Some(0)).unwrap(), []);
    assert_eq!(srv.read("log/items", None, None).unwrap().len(), 5);
}
