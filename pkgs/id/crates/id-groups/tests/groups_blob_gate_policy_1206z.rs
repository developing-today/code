//! Integration contract tests for `id-groups` blob-gate observation policy
//! scoping (`Refs #3447`, `Refs #4407`).

use id_groups::blob_gate::{BlobPolicy, Request};

#[test]
fn blob_policy_defaults_closed_and_honors_world_narrowing() {
    let default_policy = BlobPolicy::default();
    assert!(!default_policy.observe_allowed("world-alpha"));
    assert!(!default_policy.observe_allowed("world-beta"));

    let open_policy = BlobPolicy::default().with_observe();
    assert!(open_policy.observe_allowed("world-alpha"));
    assert!(open_policy.observe_allowed("world-beta"));

    let narrowed = open_policy.narrow_observe("world-private");
    assert!(!narrowed.observe_allowed("world-private"));
    assert!(narrowed.observe_allowed("world-alpha"));

    let narrowed_while_closed = BlobPolicy::default().narrow_observe("world-private");
    assert!(!narrowed_while_closed.observe_allowed("world-private"));
    assert!(!narrowed_while_closed.observe_allowed("world-alpha"));

    assert_ne!(Request::Fetch, Request::Observe);
}
