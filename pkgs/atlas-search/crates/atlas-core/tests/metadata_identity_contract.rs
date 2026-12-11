#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::metadata_identity::metadata_artifact_id;

#[test]
fn metadata_artifact_id_is_deterministic_and_content_addressed() {
    let a1 = metadata_artifact_id(br#"{"schema":"v1","count":1}"#);
    let a2 = metadata_artifact_id(br#"{"schema":"v1","count":1}"#);
    let b = metadata_artifact_id(br#"{"schema":"v1","count":2}"#);

    assert_eq!(a1, a2);
    assert_ne!(a1, b);
    assert!(!a1.is_empty());
}
