#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::error::Error;

#[test]
fn error_variants_format_informative_messages() {
    let cases = vec![
        (Error::InvalidCid("bad".to_owned()), "invalid CID: bad"),
        (
            Error::Cbor {
                offset: 4,
                message: "eof".to_owned(),
            },
            "CBOR decode error at offset 4: eof",
        ),
        (
            Error::DidMismatch {
                expected: "did:plc:a".to_owned(),
                found: "did:plc:b".to_owned(),
            },
            "DID document mismatch: expected did:plc:a, document says did:plc:b",
        ),
        (
            Error::RevRegression {
                prev: "3k2".to_owned(),
                new: "3k1".to_owned(),
            },
            "rev regression: previous rev 3k2, new rev 3k1",
        ),
        (
            Error::Fetch {
                url: "https://pds.example/xrpc".to_owned(),
                message: "timeout".to_owned(),
            },
            "fetch failed for https://pds.example/xrpc: timeout",
        ),
        (
            Error::Live("bad frame".to_owned()),
            "live follow error: bad frame",
        ),
    ];

    for (err, expected) in cases {
        assert_eq!(err.to_string(), expected);
    }
}
