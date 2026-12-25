#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::canonical_cbor::decode_canonical;
use id_core::graph::term::{MAX_TERM_BYTES, TermError};

#[test]
fn term_error_classes_display_and_from_cbor_are_stable() {
    let cbor_err = decode_canonical(&[]).unwrap_err();
    let wrapped = TermError::from(cbor_err);
    assert_eq!(wrapped.class(), "malformed");
    assert!(wrapped.to_string().contains("term encoding:"));
    assert!((&wrapped as &dyn Error).source().is_none());

    let malformed = TermError::Malformed {
        what: "term",
        problem: "must be an array",
    };
    assert_eq!(malformed.class(), "malformed");
    assert_eq!(malformed.to_string(), "term must be an array");

    let kind = TermError::UnknownKind(7);
    assert_eq!(kind.class(), "unsupported");
    assert!(kind.to_string().contains("7"));

    let profile = TermError::UnknownProfile("x".to_owned());
    assert_eq!(profile.class(), "unsupported");
    assert!(profile.to_string().contains("\"x\""));

    let too_large = TermError::TooLarge {
        len: MAX_TERM_BYTES + 1,
    };
    assert_eq!(too_large.class(), "resource_limit");
    assert!(too_large.to_string().contains(&MAX_TERM_BYTES.to_string()));
}
