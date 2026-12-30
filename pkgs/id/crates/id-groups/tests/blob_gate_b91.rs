#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_groups::blob_gate::{BlobPolicy, Request};

#[test]
fn default_blob_policy_refuses_observe_for_all_worlds() {
    let policy = BlobPolicy::default();
    assert!(!policy.observe_allowed("alpha"));
    assert!(!policy.observe_allowed("beta"));
}

#[test]
fn with_observe_allows_worlds_unless_narrowed() {
    let policy = BlobPolicy::default()
        .with_observe()
        .narrow_observe("restricted-world");
    assert!(policy.observe_allowed("open-world"));
    assert!(!policy.observe_allowed("restricted-world"));
}

#[test]
fn narrow_observe_is_idempotent_and_request_variants_are_distinct() {
    let once = BlobPolicy::default()
        .with_observe()
        .narrow_observe("secret");
    let twice = once.clone().narrow_observe("secret");
    assert_eq!(once, twice);
    assert!(!twice.observe_allowed("secret"));
    assert_ne!(Request::Fetch, Request::Observe);
}
