//! Contract tests for `atlas_core::id_projection`.

use atlas_core::id_projection::{project_run, CLAIM_KIND, PROJECTION_VERSION};

#[test]
fn id_projection_constants_and_empty_run() {
    assert_eq!(CLAIM_KIND, "attestation.claim");
    assert_eq!(PROJECTION_VERSION, "v1");

    let run = project_run(&[]).expect("empty statement slice must succeed");
    assert!(run.claims.is_empty());
}
