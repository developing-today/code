//! Integration oracle verifying `FilterName::new` accepts `/`-separated
//! valid segments and rejects empty, leading, or trailing segments.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::{AssetRefError, FilterName};

#[test]
fn filter_name_accepts_family_segments_and_rejects_empty_segments() {
    assert_eq!(
        FilterName::new("fx/sparkle").expect("valid").as_str(),
        "fx/sparkle"
    );
    assert_eq!(FilterName::new("tint").expect("valid").as_str(), "tint");

    for bad in ["", "/fx", "fx/", "fx//sparkle", "fx/Bad"] {
        assert_eq!(
            FilterName::new(bad),
            Err(AssetRefError::InvalidName(String::from(bad)))
        );
    }
}
