use fleet_queue::work::source_keys::{artifact_key, ArtifactKind, SourceError, SourceRef};

#[test]
fn source_ref_builds_canonical_uri_and_rejects_unsafe_segments() {
    let sr = SourceRef::new("github", "developing-today", "code", "issue", "10192")
        .expect("valid source ref");
    let uri = sr.canonical_uri();
    assert!(uri.contains("github"));
    assert!(uri.contains("developing-today"));
    assert!(uri.contains("10192"));

    assert!(matches!(
        SourceRef::new("", "o", "r", "issue", "1"),
        Err(SourceError::EmptySegment { .. })
    ));
    assert!(matches!(
        SourceRef::new("github", "o/x", "r", "issue", "1"),
        Err(SourceError::PathSeparator { .. })
    ));
    assert!(matches!(
        SourceRef::new("github", "..", "r", "issue", "1"),
        Err(SourceError::DotSegment { .. })
    ));
}

#[test]
fn artifact_key_is_deterministic_and_validates_extension() {
    assert_eq!(ArtifactKind::Record.as_str(), "record");
    assert_eq!(ArtifactKind::Diff.as_str(), "diff");
    assert_eq!(ArtifactKind::Summary.as_str(), "summary");

    let sr = SourceRef::new("github", "developing-today", "code", "issue", "10192").unwrap();
    let k1 = artifact_key(&sr, ArtifactKind::Record, "json").expect("valid key");
    let k2 = artifact_key(&sr, ArtifactKind::Record, "json").expect("valid key");
    assert_eq!(k1, k2);
    assert!(k1.ends_with(".json"));

    assert!(matches!(
        artifact_key(&sr, ArtifactKind::Record, ""),
        Err(SourceError::EmptyExtension)
    ));
    assert!(matches!(
        artifact_key(&sr, ArtifactKind::Record, ".json"),
        Err(SourceError::DotExtension)
    ));
}
