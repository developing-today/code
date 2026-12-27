//! ABI drift audit (2026-12-27): pure safe Rust unit test verifying `parse_bootstrap_hints`
//! extraction, deduplication, and unknown-token handling on `BootstrapHints`; contains zero
//! `unsafe` blocks, zero FFI exports, and zero Roc host ABI shims. Checked against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`; zero ABI drift observed (Refs #20792, Refs #20785).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::transport_advertisement::{BootstrapHints, parse_bootstrap_hints};

#[test]
fn parse_bootstrap_hints_extracts_dedups_and_ignores_unknown_tokens() {
    assert_eq!(parse_bootstrap_hints(&[]), BootstrapHints::default());

    let records = vec![
        "v=1 well-known=a.example rendezvous=https://r1.example unknown=foo".to_owned(),
        "well-known=b.example well-known=a.example well-known= rendezvous=".to_owned(),
        "rendezvous=https://r2.example rendezvous=https://r1.example".to_owned(),
    ];
    let hints = parse_bootstrap_hints(&records);
    assert_eq!(
        hints.well_known_hosts,
        vec!["a.example".to_owned(), "b.example".to_owned()]
    );
    assert_eq!(
        hints.rendezvous_bases,
        vec![
            "https://r1.example".to_owned(),
            "https://r2.example".to_owned()
        ]
    );
}
