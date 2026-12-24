//! Integration oracle verifying `AssetRef` and `FilterRef` require `@rev`
//! with a positive decimal integer without sign or leading zero.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::{AssetRef, AssetRefError, FilterRef};

#[test]
fn versioned_refs_reject_missing_zero_and_leading_zero_revisions() {
    let ok: AssetRef = "hero@12".parse().expect("valid asset ref");
    assert_eq!(ok.to_string(), "hero@12");
    let ok_f: FilterRef = "fx/sparkle@1".parse().expect("valid filter ref");
    assert_eq!(ok_f.to_string(), "fx/sparkle@1");

    assert_eq!(
        "hero".parse::<AssetRef>(),
        Err(AssetRefError::MissingRevision(String::from("hero")))
    );
    for bad_rev in ["", "0", "01", "+1", "-1", "abc"] {
        let raw = format!("hero@{bad_rev}");
        assert_eq!(
            raw.parse::<AssetRef>(),
            Err(AssetRefError::InvalidRevision(String::from(bad_rev)))
        );
    }
}
