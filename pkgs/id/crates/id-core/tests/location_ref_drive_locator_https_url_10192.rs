#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::location_ref::{DriveLocator, LocationError};

#[test]
fn drive_locator_enforces_https_url_and_valid_segments() {
    let loc = DriveLocator::new(
        "acct-google",
        "1AbCdEfGh",
        "https://drive.google.com/file/d/1AbCdEfGh/view",
    )
    .unwrap();
    assert_eq!(loc.account(), "acct-google");
    assert_eq!(loc.file_id(), "1AbCdEfGh");
    assert_eq!(loc.url(), "https://drive.google.com/file/d/1AbCdEfGh/view");

    assert_eq!(
        DriveLocator::new("", "f1", "https://example.com").unwrap_err(),
        LocationError::EmptyField { field: "account" }
    );
    assert_eq!(
        DriveLocator::new("acct", "", "https://example.com").unwrap_err(),
        LocationError::EmptyField { field: "file_id" }
    );
    assert_eq!(
        DriveLocator::new("acct", "f1", "").unwrap_err(),
        LocationError::EmptyField { field: "url" }
    );

    for bad_url in [
        "http://drive.google.com/file",
        "https://",
        "https://example.com/has space",
        "https://example.com/bad\tchar",
    ] {
        assert!(
            matches!(
                DriveLocator::new("acct", "f1", bad_url).unwrap_err(),
                LocationError::InvalidField { field: "url", .. }
            ),
            "expected InvalidField for {bad_url:?}"
        );
    }
}
