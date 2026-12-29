//! BlobPolicy observe-narrowing and request-kind regression tests for `id-groups`.

use id_groups::blob_gate::{BlobPolicy, Request};

#[test]
fn blob_policy_defaults_closed_and_narrows_per_world_deterministically() {
    let default_policy = BlobPolicy::default();
    assert!(!default_policy.observe_allowed("world-alpha"));
    assert!(!default_policy.observe_allowed("world-beta"));

    let mut open_policy = BlobPolicy::default().with_observe();
    for idx in 0..32usize {
        let world = format!("world-{idx:02}");
        assert!(open_policy.observe_allowed(&world));
    }

    // Narrow even-numbered worlds while keeping odd-numbered worlds observable.
    for idx in (0..32usize).step_by(2) {
        open_policy = open_policy.narrow_observe(format!("world-{idx:02}"));
    }

    for idx in 0..32usize {
        let world = format!("world-{idx:02}");
        if idx % 2 == 0 {
            assert!(!open_policy.observe_allowed(&world));
        } else {
            assert!(open_policy.observe_allowed(&world));
        }
    }

    assert_ne!(Request::Fetch, Request::Observe);
}
