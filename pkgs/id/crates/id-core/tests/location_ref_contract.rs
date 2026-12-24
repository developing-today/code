#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::location_ref::{
    DriveLocator, LaptopLocator, LocationError, LocationRef, LocatorKind, R2Locator, TypedLocator,
};
use id_core::namespace_definition::NamespaceId;

#[test]
fn typed_locators_validate_and_round_trip_tagged_strings() {
    let r2 = R2Locator::new("acct-1", "bucket-a", "dir/file.bin").expect("valid R2");
    assert_eq!(r2.account(), "acct-1");
    assert_eq!(r2.bucket(), "bucket-a");
    assert_eq!(r2.key(), "dir/file.bin");

    let laptop = LaptopLocator::new("workstation", "/home/drew/notes.md").expect("valid laptop");
    assert_eq!(laptop.hostname(), "workstation");
    assert_eq!(laptop.path(), "/home/drew/notes.md");

    let drive = DriveLocator::new("drew", "file123", "https://drive.google.com/file/d/file123")
        .expect("valid drive");
    assert_eq!(drive.account(), "drew");
    assert_eq!(drive.file_id(), "file123");

    for loc in [
        TypedLocator::from(r2),
        TypedLocator::from(laptop),
        TypedLocator::from(drive),
    ] {
        let tagged = loc.to_tagged_string();
        let parsed = TypedLocator::parse_tagged(&tagged).expect("parse tagged locator");
        assert_eq!(parsed, loc);
    }

    assert!(LaptopLocator::new("host", "relative/path").is_err());
    assert!(DriveLocator::new("drew", "f1", "http://insecure.example/f1").is_err());
}

#[test]
fn location_ref_requires_non_empty_tenant_scope() {
    let r2 = TypedLocator::from(R2Locator::new("acct", "bkt", "obj").expect("r2"));
    // LocationRef takes the namespace_definition::NamespaceId (a validated
    // name, NamespaceId::new), not the stream_record::NamespaceId ([u8; 32]).
    let ns = NamespaceId::new("main").expect("valid namespace");

    let loc_ref = LocationRef::new(r2.clone(), ns, "tenant-alpha").expect("valid location ref");
    assert_eq!(loc_ref.kind(), LocatorKind::R2);
    assert_eq!(loc_ref.tenant_scope(), "tenant-alpha");

    assert_eq!(
        LocationRef::new(r2, ns, "   "),
        Err(LocationError::MissingTenantScope)
    );
}
