#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::error::Error;

#[test]
fn error_variants_format_descriptive_messages() {
    let cid_err = Error::InvalidCid("bad prefix".to_string());
    assert!(cid_err.to_string().contains("invalid CID"));
    assert!(cid_err.to_string().contains("bad prefix"));

    let cbor_err = Error::Cbor {
        offset: 12,
        message: "unexpected EOF".to_string(),
    };
    assert!(cbor_err.to_string().contains("12"));
    assert!(cbor_err.to_string().contains("unexpected EOF"));

    let mismatch = Error::DidMismatch {
        expected: "did:plc:aaa".to_string(),
        found: "did:plc:bbb".to_string(),
    };
    assert!(mismatch.to_string().contains("did:plc:aaa"));
    assert!(mismatch.to_string().contains("did:plc:bbb"));
}

#[test]
fn rev_regression_and_fetch_errors_include_context() {
    let rev = Error::RevRegression {
        prev: "3k2a".to_string(),
        new: "3k1z".to_string(),
    };
    let rev_msg = rev.to_string();
    assert!(rev_msg.contains("3k2a"));
    assert!(rev_msg.contains("3k1z"));

    let fetch = Error::Fetch {
        url: "https://plc.directory/did:plc:xyz".to_string(),
        message: "timeout".to_string(),
    };
    let fetch_msg = fetch.to_string();
    assert!(fetch_msg.contains("plc.directory"));
    assert!(fetch_msg.contains("timeout"));
}

#[test]
fn additional_domain_error_variants_are_non_empty() {
    for err in [
        Error::NonCanonical("unsorted keys".to_string()),
        Error::InvalidDid("missing prefix".to_string()),
        Error::Signature("mismatch".to_string()),
        Error::Car("truncated".to_string()),
        Error::Mst("out of order".to_string()),
        Error::Commit("missing rev".to_string()),
        Error::Handle("dns failed".to_string()),
    ] {
        assert!(!err.to_string().is_empty());
    }
}
