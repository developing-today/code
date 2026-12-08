#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::location_ref::{
    DriveLocator, LaptopLocator, LocatorKind, R2Locator, TypedLocator,
};

#[test]
fn from_impls_preserve_variant_and_kinds_remain_strictly_disjoint() {
    let r2: TypedLocator = R2Locator::new("acct", "bkt", "a/b").unwrap().into();
    let laptop: TypedLocator = LaptopLocator::new("acct", "/bkt/a/b").unwrap().into();
    let drive: TypedLocator = DriveLocator::new("acct", "bkt", "https://example.com/a/b")
        .unwrap()
        .into();

    assert_eq!(r2.kind(), LocatorKind::R2);
    assert_eq!(laptop.kind(), LocatorKind::Laptop);
    assert_eq!(drive.kind(), LocatorKind::Drive);
    assert_ne!(r2, laptop);
    assert_ne!(r2, drive);
    assert_ne!(laptop, drive);
}
