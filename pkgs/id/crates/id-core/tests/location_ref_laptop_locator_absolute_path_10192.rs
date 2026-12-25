#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::location_ref::{LaptopLocator, LocationError};

#[test]
fn laptop_locator_enforces_absolute_path_and_clean_hostname() {
    let loc = LaptopLocator::new("mbp-pro", "/Users/drew/work/file.rs").unwrap();
    assert_eq!(loc.hostname(), "mbp-pro");
    assert_eq!(loc.path(), "/Users/drew/work/file.rs");

    assert_eq!(
        LaptopLocator::new("", "/a").unwrap_err(),
        LocationError::EmptyField { field: "hostname" }
    );
    assert_eq!(
        LaptopLocator::new("host", "").unwrap_err(),
        LocationError::EmptyField { field: "path" }
    );
    assert_eq!(
        LaptopLocator::new("host", "relative/path.txt").unwrap_err(),
        LocationError::InvalidField {
            field: "path",
            problem: "must be an absolute path",
        }
    );
    assert!(matches!(
        LaptopLocator::new("host/slash", "/a").unwrap_err(),
        LocationError::InvalidField {
            field: "hostname",
            ..
        }
    ));
    assert!(matches!(
        LaptopLocator::new("host", "/bad\x00path").unwrap_err(),
        LocationError::InvalidField { field: "path", .. }
    ));
}
