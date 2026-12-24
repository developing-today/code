#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::transport_advertisement::{rendezvous_url, subject_hash, well_known_url};

#[test]
fn well_known_and_rendezvous_urls_format_correctly() {
    let subj = "abcdef0123456789";
    assert_eq!(
        well_known_url("node.example", subj),
        "https://node.example/.well-known/id-transport-advertisement?subject=abcdef0123456789"
    );

    let hash = subject_hash(subj);
    assert_eq!(hash.len(), 64);
    assert!(hash.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    assert_ne!(hash, subject_hash("different-subject"));

    let u1 = rendezvous_url("https://rdv.example", subj);
    let u2 = rendezvous_url("https://rdv.example/", subj);
    assert_eq!(u1, u2);
    assert_eq!(u1, format!("https://rdv.example/v1/advertisement/{hash}"));
    assert!(!u1.contains(subj));
}
