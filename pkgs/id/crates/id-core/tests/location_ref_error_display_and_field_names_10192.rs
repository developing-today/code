#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::location_ref::LocationError;

#[test]
fn all_location_error_variants_format_informative_messages() {
    let cases = [
        LocationError::EmptyField { field: "bucket" },
        LocationError::InvalidField {
            field: "url",
            problem: "bad scheme",
        },
        LocationError::MissingTenantScope,
        LocationError::UnsupportedLocatorKind {
            tag: "ftp".to_owned(),
        },
        LocationError::MalformedTaggedForm {
            problem: "missing kind tag",
        },
    ];
    for err in cases {
        let msg = err.to_string();
        assert!(!msg.is_empty());
    }
    assert!(
        LocationError::UnsupportedLocatorKind {
            tag: "ftp".to_owned()
        }
        .to_string()
        .contains("ftp")
    );
}
