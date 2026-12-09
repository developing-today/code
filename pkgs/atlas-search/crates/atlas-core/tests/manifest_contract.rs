//! Contract tests for `atlas_core::manifest`.

use atlas_core::manifest::{
    Semantics, Shape, BUILTIN_DIMENSION_NAMES, GENERIC_LABELS_DDL, GENERIC_LABELS_TABLE,
    LABEL_COLUMN_ALLOWLIST, MANIFEST_DDL, MANIFEST_TABLE, SENSITIVITY_NAMESPACE,
    SUPPORTED_MANIFEST_VERSION,
};

#[test]
fn manifest_constants_and_ddls() {
    assert_eq!(MANIFEST_TABLE, "classification_manifest");
    assert_eq!(GENERIC_LABELS_TABLE, "generic_labels");
    assert!(MANIFEST_DDL.contains(MANIFEST_TABLE));
    assert!(GENERIC_LABELS_DDL.contains(GENERIC_LABELS_TABLE));
    assert_eq!(SUPPORTED_MANIFEST_VERSION, 1);
    assert_eq!(LABEL_COLUMN_ALLOWLIST, BUILTIN_DIMENSION_NAMES);
    assert_eq!(SENSITIVITY_NAMESPACE.len(), 4);
}

#[test]
fn shape_and_semantics_roundtrip() {
    for shape in [
        Shape::ScalarIn,
        Shape::JsonList,
        Shape::TimestampRange,
        Shape::GenericList,
    ] {
        assert_eq!(Shape::from_name(shape.name()), Some(shape));
    }
    assert_eq!(Shape::from_name("unknown"), None);

    for sem in [Semantics::Exact, Semantics::Pattern] {
        assert_eq!(Semantics::from_name(sem.name()), Some(sem));
    }
    assert_eq!(Semantics::from_name("fuzzy"), None);
}
