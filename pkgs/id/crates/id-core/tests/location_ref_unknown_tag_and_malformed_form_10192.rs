#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::location_ref::{LocationError, TypedLocator};

#[test]
fn rejects_missing_or_unknown_tags_and_truncated_forms() {
    assert_eq!(
        TypedLocator::parse_tagged("no-slash").unwrap_err(),
        LocationError::MalformedTaggedForm {
            problem: "missing kind tag",
        }
    );
    assert_eq!(
        TypedLocator::parse_tagged("/leading/slash").unwrap_err(),
        LocationError::MalformedTaggedForm {
            problem: "missing kind tag",
        }
    );
    assert_eq!(
        TypedLocator::parse_tagged("s3/acct/bkt/key").unwrap_err(),
        LocationError::UnsupportedLocatorKind {
            tag: "s3".to_owned(),
        }
    );

    assert!(matches!(
        TypedLocator::parse_tagged("r2/acct/bkt").unwrap_err(),
        LocationError::MalformedTaggedForm { .. }
    ));
    assert!(matches!(
        TypedLocator::parse_tagged("laptop/only-host").unwrap_err(),
        LocationError::MalformedTaggedForm { .. }
    ));
    assert!(matches!(
        TypedLocator::parse_tagged("drive/acct/file-id").unwrap_err(),
        LocationError::MalformedTaggedForm { .. }
    ));
}
