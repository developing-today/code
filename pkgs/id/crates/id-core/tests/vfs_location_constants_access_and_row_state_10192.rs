#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::vfs_location::{
    AccessClass, CONTENT_ID_PROFILES, CORE_OPTIONAL, CORE_REQUIRED, MAX_LABEL_BYTES,
    MEMBER_SEPARATOR, PRESENTATION, PROFILE_ID, Reason, RowState, SCHEMA_VERSION, project,
};
use serde_json::json;

const CID: &str =
    "content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn profile_constants_and_enum_tokens_match_spec() {
    assert_eq!(PROFILE_ID, "atlas.vfs-location/v1");
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(MAX_LABEL_BYTES, 256);
    assert_eq!(MEMBER_SEPARATOR, "!/");
    assert_eq!(CORE_REQUIRED.len(), 7);
    assert_eq!(CORE_OPTIONAL, ["occurrence_ref", "source_version_ref"]);
    assert_eq!(PRESENTATION.len(), 5);
    assert_eq!(
        CONTENT_ID_PROFILES,
        ["raw-blake3-256", "atlas-chunk-sha256-utf8"]
    );

    assert_eq!(AccessClass::FALLBACK, AccessClass::Scope);
    assert_eq!(AccessClass::parse("public"), Some(AccessClass::Public));
    assert_eq!(AccessClass::parse("scope"), Some(AccessClass::Scope));
    assert_eq!(
        AccessClass::parse("stored_unverified"),
        Some(AccessClass::StoredUnverified)
    );
    assert_eq!(AccessClass::parse("private"), None);
    assert_eq!(AccessClass::Public.as_str(), "public");
    assert_eq!(AccessClass::Scope.as_str(), "scope");
    assert_eq!(AccessClass::StoredUnverified.as_str(), "stored_unverified");

    assert_eq!(Reason::UnknownField.as_str(), "unknown-field");
    assert_eq!(Reason::MissingRequired.as_str(), "missing-required");
    assert_eq!(Reason::TypeMismatch.as_str(), "type-mismatch");
    assert_eq!(Reason::UnknownEnum.as_str(), "unknown-enum");
    assert_eq!(Reason::Unconvertible.as_str(), "unconvertible");
    assert_eq!(Reason::UnsupportedVersion.as_str(), "unsupported-version");

    assert_eq!(RowState::Fresh.as_str(), "fresh");
    assert_eq!(RowState::Unverified.as_str(), "unverified");
    assert_eq!(RowState::Stale.as_str(), "stale");
    assert_eq!(RowState::Deleted.as_str(), "deleted");
}

#[test]
fn initial_state_maps_stored_unverified_to_unverified_and_others_to_fresh() {
    for (access, expected) in [
        ("public", RowState::Fresh),
        ("scope", RowState::Fresh),
        ("stored_unverified", RowState::Unverified),
    ] {
        let proj = project(&json!({
            "schema_version": 1,
            "fields": {
                "content_id": CID,
                "locator": "laptop/h1/dir/f.txt",
                "namespace": "ns",
                "tenant_scope": "t1",
                "observed_at": 10,
                "access_class": access,
                "signer": "s1"
            }
        }));
        assert!(proj.projectable);
        assert_eq!(proj.view.unwrap().initial_state(), expected);
    }
}
