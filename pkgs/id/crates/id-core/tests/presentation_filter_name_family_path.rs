#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::{AssetRefError, FilterName, MAX_NAME_LEN};

#[test]
fn filter_name_accepts_plain_and_nested_family_paths() {
    for ok in ["tint", "fx/sparkle", "fx/glow/soft_v2.1-a", "0/1/2"] {
        let f = FilterName::new(ok).unwrap();
        assert_eq!(f.as_str(), ok);
        assert_eq!(f.to_string(), ok);
    }

    let exact_family = format!("fx/{}", "a".repeat(MAX_NAME_LEN - 3));
    assert_eq!(exact_family.len(), MAX_NAME_LEN);
    assert!(FilterName::new(&exact_family).is_ok());
}

#[test]
fn filter_name_rejects_malformed_segments_and_overlong_paths() {
    let over = format!("fx/{}", "a".repeat(MAX_NAME_LEN - 2));
    assert_eq!(over.len(), MAX_NAME_LEN + 1);

    for bad in [
        "",
        "/",
        "/tint",
        "fx/",
        "fx//glow",
        "fx/Glow",
        "fx/-glow",
        "Fx/glow",
        over.as_str(),
    ] {
        assert_eq!(
            FilterName::new(bad),
            Err(AssetRefError::InvalidName(bad.to_owned())),
            "{bad:?} should be rejected"
        );
    }
}
