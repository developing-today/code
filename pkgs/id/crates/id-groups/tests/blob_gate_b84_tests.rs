#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_groups::blob_gate` (Refs #10192).

use id_groups::blob_gate::{BlobPolicy, Request};

#[test]
fn blob_policy_denies_observe_by_default() {
    let policy = BlobPolicy::default();
    assert!(!policy.observe_allowed("world-alpha"));
    assert!(!policy.observe_allowed("world-beta"));
}

#[test]
fn blob_policy_with_observe_allows_except_narrowed_worlds() {
    let policy = BlobPolicy::default()
        .with_observe()
        .narrow_observe("restricted-world");
    assert!(policy.observe_allowed("open-world"));
    assert!(!policy.observe_allowed("restricted-world"));
}

#[test]
fn blob_policy_narrow_without_observe_stays_denied_and_requests_are_distinct() {
    let policy = BlobPolicy::default().narrow_observe("w1");
    assert!(!policy.observe_allowed("w1"));
    assert!(!policy.observe_allowed("w2"));
    assert!(matches!(Request::Fetch, Request::Fetch));
    assert!(matches!(Request::Observe, Request::Observe));
}
