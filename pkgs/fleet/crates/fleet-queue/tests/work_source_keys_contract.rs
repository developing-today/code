use fleet_queue::work::source_keys::{ArtifactKind, SourceError, SourceRef, artifact_key};

#[test]
fn source_ref_builds_canonical_uri_and_rejects_unsafe_segments() {
    let sr = SourceRef::new(
        "github",
        "github.com",
        "123",
        "issue",
        "10192",
        None,
        "developing-today",
        "code",
        "10192",
    )
    .expect("valid source ref");
    let source_key = sr.source_key();
    assert_eq!(source_key, "github:github.com:r123:issue:10192");

    assert!(matches!(
        SourceRef::new(
            "not-github",
            "github.com",
            "123",
            "issue",
            "1",
            None,
            "o",
            "r",
            "1"
        ),
        Err(SourceError::UnknownProvider(_))
    ));
    assert!(matches!(
        SourceRef::new(
            "github", "bad/host", "123", "issue", "1", None, "o", "r", "1"
        ),
        Err(SourceError::BadHost(_))
    ));
    assert!(matches!(
        SourceRef::new(
            "github",
            "github.com",
            "123",
            "..",
            "1",
            None,
            "o",
            "r",
            "1"
        ),
        Err(SourceError::DotSegment { .. })
    ));
}

#[test]
fn artifact_key_is_deterministic_and_validates_extension() {
    let sr = SourceRef::new(
        "github",
        "github.com",
        "123",
        "issue",
        "10192",
        None,
        "developing-today",
        "code",
        "10192",
    )
    .unwrap();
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
