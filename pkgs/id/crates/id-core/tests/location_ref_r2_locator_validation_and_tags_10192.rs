#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::location_ref::{LocationError, R2Locator};

#[test]
fn r2_locator_accepts_hierarchical_key_and_rejects_bad_segments() {
    let loc = R2Locator::new("acct-1", "bucket-main", "2026/12/photo.png").unwrap();
    assert_eq!(loc.account(), "acct-1");
    assert_eq!(loc.bucket(), "bucket-main");
    assert_eq!(loc.key(), "2026/12/photo.png");

    assert_eq!(
        R2Locator::new("", "b", "k").unwrap_err(),
        LocationError::EmptyField { field: "account" }
    );
    assert_eq!(
        R2Locator::new("a", "", "k").unwrap_err(),
        LocationError::EmptyField { field: "bucket" }
    );
    assert_eq!(
        R2Locator::new("a", "b", "").unwrap_err(),
        LocationError::EmptyField { field: "key" }
    );

    assert!(matches!(
        R2Locator::new("a/b", "bkt", "k").unwrap_err(),
        LocationError::InvalidField {
            field: "account",
            ..
        }
    ));
    assert!(matches!(
        R2Locator::new("acct", "bkt with space", "k").unwrap_err(),
        LocationError::InvalidField {
            field: "bucket",
            ..
        }
    ));
    assert!(matches!(
        R2Locator::new("acct", "bkt", "bad\nkey").unwrap_err(),
        LocationError::InvalidField { field: "key", .. }
    ));
}
