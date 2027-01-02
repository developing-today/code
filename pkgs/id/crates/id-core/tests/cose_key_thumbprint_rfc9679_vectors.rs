//! ABI.md boundary audit (Run 254, `2027-01-01T19:31:42Z` / `2027-01-01T13:31:42-0600`).
//!
//! This Rust test vector suite exercises RFC 9679 COSE Key Thumbprints purely on
//! the native host side and does not export or call any Wasm32 guest symbols
//! (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

//! RFC 9679 COSE Key Thumbprint vectors (#26924).
//!
//! Oracle: the EC2 vector is RFC 9679 section 6 verbatim (input
//! hex, SHA-256 thumbprint and `ckt` URI). The other inputs,
//! thumbprints and URIs were computed by an independent encoder
//! (a few lines of Python: map keys sorted by encoded bytes,
//! `hashlib.sha256`, unpadded base64url), not by this crate.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::Value;
use id_core::cose_key_thumbprint::{CoseKey, Curve, HashName, ThumbprintError, parse_ckt_uri};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

const RFC_X: &str = "65eda5a12577c2bae829437fe338701a10aaa375e1bb5b5de108de439c08551d";
const RFC_Y: &str = "1e52ed75701163f7f9e40ddf9f341b3dc9ba860af7e0ca7ca7e9eecd0084d19c";

fn rfc_key() -> CoseKey {
    CoseKey::Ec2 {
        crv: Curve::Id(1),
        x: unhex(RFC_X),
        y: unhex(RFC_Y),
    }
}

/// RFC 9679 section 6: input bytes, thumbprint and URI.
#[test]
fn rfc_9679_example() {
    let key = rfc_key();
    assert_eq!(
        hex(&key.thumbprint_input().unwrap()),
        format!("a401022001215820{RFC_X}225820{RFC_Y}")
    );
    assert_eq!(
        hex(&key.thumbprint(HashName::Sha256).unwrap()),
        "496bd8afadf307e5b08c64b0421bf9dc01528a344a43bda88fadd1669da253ec"
    );
    let uri = "urn:ietf:params:oauth:ckt:sha-256:SWvYr63zB-WwjGSwQhv53AFSijRKQ72oj63RZp2iU-w";
    assert_eq!(key.ckt_uri(HashName::Sha256).unwrap(), uri);
    assert!(key.matches_ckt_uri(uri).unwrap());
}

/// Every key type in the RFC 9679 table.
#[test]
fn key_type_vectors() {
    let cases = [
        (
            CoseKey::ed25519(core::array::from_fn(|i| u8::try_from(i).unwrap())),
            "a301012006215820000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
            "urn:ietf:params:oauth:ckt:sha-256:Cu1U6wjIQNYdlmnQ7JCF6i-m4HYKX3n20My6-z1VshE",
        ),
        (
            CoseKey::Symmetric {
                k: b"secret-key-16byt".to_vec(),
            },
            "a2010420507365637265742d6b65792d3136627974",
            "urn:ietf:params:oauth:ckt:sha-256:121Q9mheqbNbjX-kjrEZ9TSjItCadFltfDzYHkB5cek",
        ),
        (
            CoseKey::Rsa {
                n: vec![0xc5; 16],
                e: vec![1, 0, 1],
            },
            "a301032050c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c52143010001",
            "urn:ietf:params:oauth:ckt:sha-256:1rgRxv7EZaoQC5J0zlSfyREOMW6GvtJkMwrtHhrn4Xk",
        ),
        (
            CoseKey::HssLms { public: vec![7; 8] },
            "a2010520480707070707070707",
            "urn:ietf:params:oauth:ckt:sha-256:yF9yYlvSi4w8-xz22qdDklev5VaM3zmcEZks4pAxKmg",
        ),
        (
            CoseKey::Okp {
                crv: Curve::Name("X25519-custom".to_owned()),
                x: vec![0; 32],
            },
            "a30101206d5832353531392d637573746f6d2158200000000000000000000000000000000000000000000000000000000000000000",
            "urn:ietf:params:oauth:ckt:sha-256:rbOW3im1Z4L0wWlvyioXApDV6I-VpwgXZ1plbwt85i8",
        ),
    ];
    for (key, input, uri) in cases {
        assert_eq!(hex(&key.thumbprint_input().unwrap()), input);
        assert_eq!(key.ckt_uri(HashName::Sha256).unwrap(), uri);
    }
}

/// Optional parameters (`kid`, `alg`, private `d`) never change the
/// thumbprint, whatever order the full key lists them in.
#[test]
fn optional_parameters_are_left_out() {
    let full = Value::Map(vec![
        (Value::UInt(2), Value::Bytes(b"key-1".to_vec())),
        (Value::Int(-4), Value::Bytes(vec![9; 32])),
        (Value::Int(-3), Value::Bytes(unhex(RFC_Y))),
        (Value::UInt(3), Value::Int(-7)),
        (Value::Int(-2), Value::Bytes(unhex(RFC_X))),
        (Value::UInt(1), Value::UInt(2)),
        (Value::Int(-1), Value::UInt(1)),
    ]);
    let key = CoseKey::from_cose_key(&full).unwrap();
    assert_eq!(key, rfc_key());
    assert_eq!(
        key.ckt_uri(HashName::Sha256).unwrap(),
        "urn:ietf:params:oauth:ckt:sha-256:SWvYr63zB-WwjGSwQhv53AFSijRKQ72oj63RZp2iU-w"
    );
}

/// Keys with no RFC 9679 thumbprint fail closed.
#[test]
fn unreducible_keys_are_refused() {
    let map = |entries: Vec<(Value, Value)>| Value::Map(entries);
    let cases = [
        (Value::UInt(1), ThumbprintError::NotAMap),
        (map(vec![]), ThumbprintError::MissingKeyType),
        (
            map(vec![(Value::UInt(1), Value::Text("OKP".to_owned()))]),
            ThumbprintError::MissingKeyType,
        ),
        (
            map(vec![(Value::UInt(1), Value::UInt(6))]),
            ThumbprintError::UnsupportedKeyType,
        ),
        (
            map(vec![
                (Value::UInt(1), Value::UInt(1)),
                (Value::Int(-1), Value::UInt(6)),
            ]),
            ThumbprintError::InvalidParameter { label: -2 },
        ),
        (
            map(vec![
                (Value::UInt(1), Value::UInt(2)),
                (Value::Int(-1), Value::UInt(1)),
                (Value::Int(-2), Value::Bytes(unhex(RFC_X))),
                (Value::Int(-3), Value::Bool(true)),
            ]),
            ThumbprintError::InvalidParameter { label: -3 },
        ),
        (
            map(vec![
                (Value::UInt(1), Value::UInt(1)),
                (Value::Int(-1), Value::Bytes(vec![6])),
                (Value::Int(-2), Value::Bytes(vec![0; 32])),
            ]),
            ThumbprintError::InvalidParameter { label: -1 },
        ),
    ];
    for (value, expected) in cases {
        assert_eq!(CoseKey::from_cose_key(&value).unwrap_err(), expected);
    }
}

/// URI parsing: unknown hash names, bad encodings and lengths are
/// refused; another hash name computes its own thumbprint.
#[test]
fn ckt_uri_parsing() {
    let key = rfc_key();
    for (uri, expected) in [
        (
            "urn:ietf:params:oauth:jkt:sha-256:AA",
            ThumbprintError::NotACktUri,
        ),
        (
            "urn:ietf:params:oauth:ckt:sha-256",
            ThumbprintError::NotACktUri,
        ),
        (
            "urn:ietf:params:oauth:ckt:sha256:SWvYr63zB-WwjGSwQhv53AFSijRKQ72oj63RZp2iU-w",
            ThumbprintError::UnknownHashName,
        ),
        (
            "urn:ietf:params:oauth:ckt:sha-256:SWvYr63zB-WwjGSwQhv53AFSijRKQ72oj63RZp2iU-w=",
            ThumbprintError::InvalidEncoding,
        ),
        (
            "urn:ietf:params:oauth:ckt:sha-256:SWvYr63zB+WwjGSwQhv53AFSijRKQ72oj63RZp2iU-w",
            ThumbprintError::InvalidEncoding,
        ),
        (
            "urn:ietf:params:oauth:ckt:sha-256:SWvYr63zB-WwjGSwQhv53AFSijRKQ72oj63RZp2iU-x",
            ThumbprintError::InvalidEncoding,
        ),
        (
            "urn:ietf:params:oauth:ckt:sha-256:SWvY",
            ThumbprintError::WrongLength,
        ),
    ] {
        assert_eq!(parse_ckt_uri(uri).unwrap_err(), expected, "{uri}");
        assert_eq!(key.matches_ckt_uri(uri).unwrap_err(), expected, "{uri}");
    }
    let other = CoseKey::ed25519([0; 32]);
    assert!(
        !other
            .matches_ckt_uri(
                "urn:ietf:params:oauth:ckt:sha-256:SWvYr63zB-WwjGSwQhv53AFSijRKQ72oj63RZp2iU-w"
            )
            .unwrap()
    );
    let sha512 = key.ckt_uri(HashName::Sha512).unwrap();
    let (hash, bytes) = parse_ckt_uri(&sha512).unwrap();
    assert_eq!(hash, HashName::Sha512);
    assert_eq!(bytes.len(), 64);
    assert!(key.matches_ckt_uri(&sha512).unwrap());
}
