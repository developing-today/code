use atlas_proto::{SearchMode, Sensitivity, VectorBackend};

#[test]
fn sensitivity_ladder_names_and_clamping() {
    assert!(Sensitivity::Public < Sensitivity::Internal);
    assert!(Sensitivity::Internal < Sensitivity::Private);
    assert!(Sensitivity::Private < Sensitivity::Sensitive);

    assert_eq!(
        Sensitivity::from_name("shareable"),
        Some(Sensitivity::Public)
    );
    assert_eq!(
        Sensitivity::from_name("personal"),
        Some(Sensitivity::Internal)
    );
    assert_eq!(
        Sensitivity::from_name("local-only"),
        Some(Sensitivity::Private)
    );
    assert_eq!(
        Sensitivity::from_name("secret-bearing"),
        Some(Sensitivity::Sensitive)
    );
    assert_eq!(Sensitivity::from_name("unknown"), None);

    assert_eq!(
        Sensitivity::from_ceiling_name("public"),
        Some(Sensitivity::Public)
    );
    assert_eq!(
        Sensitivity::from_ceiling_name("sensitive"),
        Some(Sensitivity::Sensitive)
    );
    assert_eq!(Sensitivity::Public.canonical_name(), "public");
    assert_eq!(Sensitivity::Sensitive.name(), "secret-bearing");

    assert_eq!(
        Sensitivity::Sensitive.clamped_to(Sensitivity::Internal),
        Sensitivity::Internal
    );
    assert_eq!(
        Sensitivity::Public.clamped_to(Sensitivity::Private),
        Sensitivity::Public
    );
}

#[test]
fn search_mode_and_vector_backend_round_trip() {
    for (mode, name) in [
        (SearchMode::Fts, "fts"),
        (SearchMode::Vector, "vector"),
        (SearchMode::Hybrid, "hybrid"),
    ] {
        assert_eq!(mode.name(), name);
        assert_eq!(SearchMode::from_name(name), Some(mode));
    }
    assert_eq!(SearchMode::default(), SearchMode::Hybrid);

    for (backend, name) in [
        (VectorBackend::Scan, "scan"),
        (VectorBackend::IndexFixed, "index-fixed"),
        (VectorBackend::IndexFill, "index-fill"),
    ] {
        assert_eq!(VectorBackend::from_name(name), Some(backend));
    }
    assert_eq!(VectorBackend::default(), VectorBackend::Scan);
}
