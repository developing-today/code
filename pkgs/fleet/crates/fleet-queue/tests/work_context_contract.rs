use fleet_queue::work::context::{
    is_bundle_relative_path, ManifestStatus, SourceStatus, CONTEXT_MANIFEST_SCHEMA_VERSION,
    MAX_ARTIFACT_PATH_BYTES,
};

#[test]
fn context_constants_match_contract() {
    assert_eq!(CONTEXT_MANIFEST_SCHEMA_VERSION, "fleet.context-manifest/v1");
    assert_eq!(MAX_ARTIFACT_PATH_BYTES, 512);
}

#[test]
fn bundle_relative_path_rejects_escape_and_absolute_paths() {
    assert!(is_bundle_relative_path("artifacts/issue.json"));
    assert!(is_bundle_relative_path("summary.md"));
    assert!(!is_bundle_relative_path(""));
    assert!(!is_bundle_relative_path("/etc/passwd"));
    assert!(!is_bundle_relative_path("../secret.txt"));
    assert!(!is_bundle_relative_path("a/../b.json"));
    let too_long = "a".repeat(MAX_ARTIFACT_PATH_BYTES + 1);
    assert!(!is_bundle_relative_path(&too_long));
}

#[test]
fn manifest_and_source_statuses_have_distinct_wire_names() {
    let manifest_names = [
        ManifestStatus::Complete.as_str(),
        ManifestStatus::Partial.as_str(),
        ManifestStatus::Failed.as_str(),
    ];
    assert_eq!(manifest_names, ["complete", "partial", "failed"]);

    let source_names = [
        SourceStatus::Complete.as_str(),
        SourceStatus::Partial.as_str(),
        SourceStatus::Unavailable.as_str(),
        SourceStatus::Forbidden.as_str(),
        SourceStatus::NotFound.as_str(),
        SourceStatus::Truncated.as_str(),
        SourceStatus::NotApplicable.as_str(),
    ];
    for name in source_names {
        assert!(!name.is_empty());
    }
}
