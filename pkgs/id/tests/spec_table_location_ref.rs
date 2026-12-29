//! Spec-derived test table: `location_ref` locator kind tags,
//! `R2Locator`/`LaptopLocator`/`DriveLocator` validation, `TypedLocator`
//! canonical tagged string round-trip, and `LocationRef` tenant scoping.
//!
//! Workstream: #20793 (Epic #20785; Refs #9083).
//! Source contract: `pkgs/id/crates/id-core/src/location_ref.rs:50-592`.
//!
//! Coverage statement:
//! - Covered: `LocatorKind::tag` and `parse_tag` (valid and unknown),
//!   `TypedLocator::to_tagged_string` and `parse_tagged` round-trip for
//!   `R2`, `Laptop`, and `Drive` variants, constructor rejection classes
//!   (`EmptyField`, `InvalidField`), tagged parse errors (`MalformedTaggedForm`,
//!   `UnsupportedLocatorKind`), and `LocationRef::new` / `in_scope` tenancy
//!   checks (`MissingTenantScope`, control-character rejection).
//! - Not covered: persistence or remote backend I/O.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::location_ref::{
    DriveLocator, LaptopLocator, LocationError, LocationRef, LocatorKind, R2Locator, TypedLocator,
};
use id_core::namespace_definition::NamespaceId;

#[test]
fn spec_table_locator_kind_tags() {
    for (tag, expected) in [
        ("r2", LocatorKind::R2),
        ("laptop", LocatorKind::Laptop),
        ("drive", LocatorKind::Drive),
    ] {
        assert_eq!(LocatorKind::parse_tag(tag).unwrap(), expected);
        assert_eq!(expected.tag(), tag);
    }

    assert_eq!(
        LocatorKind::parse_tag("s3").unwrap_err(),
        LocationError::UnsupportedLocatorKind {
            tag: "s3".to_owned(),
        }
    );
}

#[test]
fn spec_table_typed_locator_tagged_string_round_trip() {
    let r2 = TypedLocator::from(R2Locator::new("acct-1", "media", "a/b/c.bin").unwrap());
    let laptop =
        TypedLocator::from(LaptopLocator::new("thinkpad", "/home/alice/docs/note.md").unwrap());
    let drive = TypedLocator::from(
        DriveLocator::new(
            "user@example.com",
            "1abcDEF_234",
            "https://drive.google.com/file/d/1abcDEF_234/view",
        )
        .unwrap(),
    );

    let table: [(&str, TypedLocator, LocatorKind, &str); 3] = [
        (
            "r2_nested_key",
            r2,
            LocatorKind::R2,
            "r2/acct-1/media/a/b/c.bin",
        ),
        (
            "laptop_abs_path",
            laptop,
            LocatorKind::Laptop,
            "laptop/thinkpad/home/alice/docs/note.md",
        ),
        (
            "drive_https_url",
            drive,
            LocatorKind::Drive,
            "drive/user@example.com/1abcDEF_234/https://drive.google.com/file/d/1abcDEF_234/view",
        ),
    ];

    for (label, locator, expected_kind, expected_tagged) in table {
        assert_eq!(locator.kind(), expected_kind, "{label}: kind");
        let tagged = locator.to_tagged_string();
        assert_eq!(tagged, expected_tagged, "{label}: tagged string");
        let parsed = TypedLocator::parse_tagged(&tagged).unwrap();
        assert_eq!(parsed, locator, "{label}: round trip");
    }
}

#[test]
fn spec_table_locator_validation_and_parse_errors() {
    // Empty fields rejected with EmptyField.
    assert_eq!(
        R2Locator::new("", "bucket", "key").unwrap_err(),
        LocationError::EmptyField { field: "account" }
    );
    assert_eq!(
        LaptopLocator::new("host", "").unwrap_err(),
        LocationError::EmptyField { field: "path" }
    );
    assert_eq!(
        DriveLocator::new("acct", "fid", "").unwrap_err(),
        LocationError::EmptyField { field: "url" }
    );

    // Relative laptop path rejected with InvalidField.
    assert!(matches!(
        LaptopLocator::new("host", "relative/path.txt").unwrap_err(),
        LocationError::InvalidField { field: "path", .. }
    ));

    // Non-https or whitespace Drive URL rejected with InvalidField.
    for bad_url in [
        "http://drive.google.com/file/d/1",
        "https://",
        "https://drive.google.com/has space",
    ] {
        assert!(
            matches!(
                DriveLocator::new("acct", "fid", bad_url).unwrap_err(),
                LocationError::InvalidField { field: "url", .. }
            ),
            "{bad_url}: expected InvalidField"
        );
    }

    // Tagged parse errors.
    assert!(matches!(
        TypedLocator::parse_tagged("no-slash").unwrap_err(),
        LocationError::MalformedTaggedForm { .. }
    ));
    assert!(matches!(
        TypedLocator::parse_tagged("/missing-tag").unwrap_err(),
        LocationError::MalformedTaggedForm { .. }
    ));
    assert_eq!(
        TypedLocator::parse_tagged("s3/acct/bucket/key").unwrap_err(),
        LocationError::UnsupportedLocatorKind {
            tag: "s3".to_owned(),
        }
    );
}

#[test]
fn spec_table_location_ref_tenant_scoping() {
    let locator = TypedLocator::from(R2Locator::new("acct", "bkt", "obj").unwrap());
    let ns_a = NamespaceId::new("assets").unwrap();
    let ns_b = NamespaceId::new("other").unwrap();

    // Empty or whitespace tenant scope rejected.
    for empty_scope in ["", "   \t "] {
        assert_eq!(
            LocationRef::new(locator.clone(), ns_a.clone(), empty_scope).unwrap_err(),
            LocationError::MissingTenantScope
        );
    }

    // Control characters in tenant scope rejected.
    assert!(matches!(
        LocationRef::new(locator.clone(), ns_a.clone(), "tenant\n1").unwrap_err(),
        LocationError::InvalidField {
            field: "tenant_scope",
            ..
        }
    ));

    // Valid LocationRef enforces both namespace and tenant_scope in in_scope().
    let loc_ref = LocationRef::new(locator.clone(), ns_a.clone(), "tenant-alpha").unwrap();
    assert_eq!(loc_ref.kind(), LocatorKind::R2);
    assert_eq!(loc_ref.namespace(), &ns_a);
    assert_eq!(loc_ref.tenant_scope(), "tenant-alpha");
    assert!(loc_ref.in_scope(&ns_a, "tenant-alpha"));
    assert!(!loc_ref.in_scope(&ns_a, "tenant-beta"));
    assert!(!loc_ref.in_scope(&ns_b, "tenant-alpha"));

    let (parts_loc, parts_ns, parts_scope) = loc_ref.into_parts();
    assert_eq!(parts_loc, locator);
    assert_eq!(parts_ns, ns_a);
    assert_eq!(parts_scope, "tenant-alpha");
}
