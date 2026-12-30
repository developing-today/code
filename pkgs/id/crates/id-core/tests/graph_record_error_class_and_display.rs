//! Integration tests pinning `id_core::graph::record::RecordError` class names,
//! Display formatting, `From` conversions, and module constants.
//!
//! ABI boundary: pure Rust integration test for `id_core::graph::record::RecordError`;
//! defines no `extern` FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::CborError;
use id_core::graph::record::{
    GRAPH_RECORD_DOMAIN, MAX_TRIPLES, RECORD_ID_PROFILE, RecordError, SCHEMA_VERSION,
};
use id_core::graph::term::TermError;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::EnvelopeError;

#[test]
fn record_error_classes_display_and_constants_are_pinned() {
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(GRAPH_RECORD_DOMAIN, "id/graph-record");
    assert_eq!(RECORD_ID_PROFILE, HashProfile::RawBlake3_256);
    assert_eq!(MAX_TRIPLES, 4096);

    assert_eq!(
        RecordError::from(CborError::TrailingBytes).class(),
        "malformed"
    );
    assert_eq!(
        RecordError::from(TermError::UnknownKind(9)).class(),
        "unsupported"
    );
    assert_eq!(
        RecordError::from(EnvelopeError::BadSignature).class(),
        "bad_signature"
    );

    let cases = [
        (
            RecordError::Field {
                field: "v",
                problem: "is missing",
            },
            "malformed",
            "field v: is missing",
        ),
        (
            RecordError::UnsupportedSchema(2),
            "unsupported",
            "unsupported graph record schema 2",
        ),
        (
            RecordError::TooManyTriples(4097),
            "resource_limit",
            "4097 triples, over the 4096-triple limit",
        ),
        (
            RecordError::WrongDomain("x".to_owned()),
            "malformed",
            "signed for domain \"x\"",
        ),
        (
            RecordError::GraphMismatch,
            "malformed",
            "envelope and payload name different graphs",
        ),
        (
            RecordError::SelfReference,
            "self_reference",
            "record references its own identity",
        ),
    ];
    for (err, class, msg) in cases {
        assert_eq!(err.class(), class);
        assert_eq!(err.to_string(), msg);
    }
}
