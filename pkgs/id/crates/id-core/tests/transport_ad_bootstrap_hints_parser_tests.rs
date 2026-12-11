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
        "v=1 well-known=a.example rendezvous=https://r1.example unknown=foo".to_string(),
        "well-known=b.example well-known=a.example well-known= rendezvous=".to_string(),
        "rendezvous=https://r2.example rendezvous=https://r1.example".to_string(),
    ];
    let hints = parse_bootstrap_hints(&records);
    assert_eq!(
        hints.well_known_hosts,
        vec!["a.example".to_string(), "b.example".to_string()]
    );
    assert_eq!(
        hints.rendezvous_bases,
        vec![
            "https://r1.example".to_string(),
            "https://r2.example".to_string()
        ]
    );
}
