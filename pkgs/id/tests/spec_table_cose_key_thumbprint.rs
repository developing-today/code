//! Spec-derived test table: RFC 9679 COSE Key Thumbprints & ckt URIs (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/cose_key_thumbprint.rs` (#26924).
//!
//! - Required `COSE_Key` parameters by `kty` (RFC 9679 s4):
//!   - 1 (OKP): `crv (-1)`, `x (-2)`
//!   - 2 (EC2): `crv (-1)`, `x (-2)`, `y (-3)` (uncompressed bytes only)
//!   - 3 (RSA): `n (-1)`, `e (-2)`
//!   - 4 (Symmetric): `k (-1)`
//!   - 5 (HSS-LMS): `pub (-1)`
//! - Optional/private parameters (`kid`, `alg`, `key_ops`, `d`) are stripped so
//!   labelled and unlabelled forms produce identical thumbprints.
//! - `HashName`: `sha-256` (32 bytes), `sha-384` (48 bytes), `sha-512` (64 bytes).
//! - `ckt` URI: `urn:ietf:params:oauth:ckt:<hash-name>:<unpadded base64url>`.
//! - Non-map inputs, missing/non-integer `kty`, unsupported `kty`, missing or
//!   mistyped required parameters (including compressed boolean EC2 `y`), bad
//!   URI prefixes, unknown hash names, padded/non-canonical base64url, and
//!   wrong digest lengths all fail closed with typed `ThumbprintError` variants.
//!
//! Coverage statement: covers all 5 `CoseKey` variants, optional-parameter
//! invariance, `HashName` metadata, `ckt_uri`/`parse_ckt_uri`/`matches_ckt_uri`
//! roundtrips across all 3 hashes, and the complete fail-closed
//! `ThumbprintError` table.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::Value;
use id_core::cose_key_thumbprint::{
    CKT_URI_PREFIX, CRV_ED25519, CoseKey, Curve, HashName, ThumbprintError, parse_ckt_uri,
};

#[test]
fn cose_key_hash_name_metadata_and_ckt_uri_roundtrip_table() {
    assert_eq!(CKT_URI_PREFIX, "urn:ietf:params:oauth:ckt:");
    assert_eq!(CRV_ED25519, 6);

    let key = CoseKey::ed25519([0x42u8; 32]);
    let other_key = CoseKey::ed25519([0x43u8; 32]);

    let hashes: &[(HashName, &str, usize)] = &[
        (HashName::Sha256, "sha-256", 32),
        (HashName::Sha384, "sha-384", 48),
        (HashName::Sha512, "sha-512", 64),
    ];

    for &(hash, exp_name, exp_len) in hashes {
        assert_eq!(hash.as_str(), exp_name);
        assert_eq!(hash.digest_len(), exp_len);

        let tp = key.thumbprint(hash).expect("thumbprint");
        assert_eq!(tp.len(), exp_len);

        let uri = key.ckt_uri(hash).expect("ckt_uri");
        assert!(uri.starts_with(&format!("{CKT_URI_PREFIX}{exp_name}:")));
        assert!(!uri.contains('='), "ckt URI must use unpadded base64url");

        let (parsed_hash, parsed_tp) = parse_ckt_uri(&uri).expect("parse_ckt_uri");
        assert_eq!(parsed_hash, hash);
        assert_eq!(parsed_tp, tp);

        assert_eq!(key.matches_ckt_uri(&uri), Ok(true));
        assert_eq!(other_key.matches_ckt_uri(&uri), Ok(false));
    }
}

#[test]
fn cose_key_five_key_types_and_optional_param_invariance_table() {
    let okp = CoseKey::Okp {
        crv: Curve::Id(CRV_ED25519),
        x: vec![1, 2, 3, 4],
    };
    let ec2 = CoseKey::Ec2 {
        crv: Curve::Id(1),
        x: vec![0xaa; 32],
        y: vec![0xbb; 32],
    };
    let rsa = CoseKey::Rsa {
        n: vec![0x01, 0x02, 0x03],
        e: vec![0x01, 0x00, 0x01],
    };
    let sym = CoseKey::Symmetric {
        k: vec![0xde, 0xad],
    };
    let hss = CoseKey::HssLms {
        public: vec![0xbe, 0xef],
    };

    for key in [&okp, &ec2, &rsa, &sym, &hss] {
        let mut entries = match key.required_parameters() {
            Value::Map(e) => e,
            _ => panic!("required_parameters must return Value::Map"),
        };
        // Attach optional kid (2), alg (3), and private d (-4); thumbprint must be identical.
        entries.push((Value::UInt(2), Value::Bytes(b"key-id".to_vec())));
        entries.push((Value::UInt(3), Value::Int(-8)));
        entries.push((Value::Int(-4), Value::Bytes(vec![0x99; 32])));
        let reduced = CoseKey::from_cose_key(&Value::Map(entries)).expect("reduce full COSE_Key");
        assert_eq!(&reduced, key);
        assert_eq!(
            reduced.thumbprint(HashName::Sha256),
            key.thumbprint(HashName::Sha256)
        );
    }
}

#[test]
fn cose_key_fail_closed_error_table() {
    let key_cases: &[(&str, Value, ThumbprintError)] = &[
        (
            "non-map COSE_Key",
            Value::Array(vec![]),
            ThumbprintError::NotAMap,
        ),
        (
            "missing kty",
            Value::Map(vec![]),
            ThumbprintError::MissingKeyType,
        ),
        (
            "non-integer kty",
            Value::Map(vec![(Value::UInt(1), Value::Text("OKP".to_string()))]),
            ThumbprintError::MissingKeyType,
        ),
        (
            "unsupported kty 99",
            Value::Map(vec![(Value::UInt(1), Value::UInt(99))]),
            ThumbprintError::UnsupportedKeyType,
        ),
        (
            "OKP missing crv (-1)",
            Value::Map(vec![
                (Value::UInt(1), Value::UInt(1)),
                (Value::Int(-2), Value::Bytes(vec![1])),
            ]),
            ThumbprintError::InvalidParameter { label: -1 },
        ),
        (
            "EC2 compressed boolean y (-3) rejected",
            Value::Map(vec![
                (Value::UInt(1), Value::UInt(2)),
                (Value::Int(-1), Value::UInt(1)),
                (Value::Int(-2), Value::Bytes(vec![1; 32])),
                (Value::Int(-3), Value::Bool(true)),
            ]),
            ThumbprintError::InvalidParameter { label: -3 },
        ),
        (
            "Symmetric missing k (-1)",
            Value::Map(vec![(Value::UInt(1), Value::UInt(4))]),
            ThumbprintError::InvalidParameter { label: -1 },
        ),
    ];

    for (note, val, expected) in key_cases {
        assert_eq!(CoseKey::from_cose_key(val), Err(expected.clone()), "{note}");
    }

    let uri_cases: &[(&str, &str, ThumbprintError)] = &[
        (
            "wrong prefix",
            "urn:example:sha-256:AAAA",
            ThumbprintError::NotACktUri,
        ),
        (
            "missing hash separator",
            "urn:ietf:params:oauth:ckt:sha-256",
            ThumbprintError::NotACktUri,
        ),
        (
            "unknown hash md5",
            "urn:ietf:params:oauth:ckt:md5:AAAAAAAAAAAAAAAAAAAAAA",
            ThumbprintError::UnknownHashName,
        ),
        (
            "padded base64url rejected",
            "urn:ietf:params:oauth:ckt:sha-256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            ThumbprintError::InvalidEncoding,
        ),
        (
            "wrong digest length for sha-256 (3 bytes instead of 32)",
            "urn:ietf:params:oauth:ckt:sha-256:AAAA",
            ThumbprintError::WrongLength,
        ),
    ];

    for (note, uri, expected) in uri_cases {
        assert_eq!(parse_ckt_uri(uri), Err(expected.clone()), "{note}");
    }
}
