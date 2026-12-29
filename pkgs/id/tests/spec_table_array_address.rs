//! Spec-derived test table: ArrayAddress canonical binary & URI codec (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/array_address.rs` (Slice A9118-array-codec, #10182).
//!
//! - `FORMAT_VERSION == 0x01`.
//! - Three-way slot distinction: omitted index (`None`), explicit null slot
//!   (`Some(None)`), and empty-bytes slot (`Some(Some(&[]))`).
//! - `encode()` produces `version(1) || slot_count(u64 BE) || per slot`, with
//!   exact byte length `encoded_len()`, and `decode(encode(x)) == Ok(x)`.
//! - `to_uri_tokens()` emits `""` for empty, `~` for null, and `b.` +
//!   uppercase percent-encoded bytes (RFC 3986 unreserved bytes literal),
//!   joined by `/`; `from_uri_tokens` accepts lowercase hex escapes and
//!   normalizes on re-encode.
//! - Non-canonical binary inputs and malformed URI tokens fail closed with
//!   typed `DecodeError` variants.
//!
//! Coverage statement: covers slot accessors/prefix/with_slot, binary
//! roundtrip and `encoded_len()`, URI token formatting/parsing/`Display`/`FromStr`,
//! `Ord` ordering, and all testable `DecodeError` variants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::{ArrayAddress, DecodeError, FORMAT_VERSION};

#[test]
fn array_address_three_way_slots_and_prefix_table() {
    assert_eq!(FORMAT_VERSION, 0x01);

    let empty = ArrayAddress::empty();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.slot(0), None);

    let addr = empty
        .with_slot(None)
        .with_slot(Some(vec![]))
        .with_slot(Some(b"hi".to_vec()));
    assert_eq!(addr.len(), 3);
    assert_eq!(addr.slot(0), Some(None), "null slot");
    assert_eq!(addr.slot(1), Some(Some(&[][..])), "empty bytes slot");
    assert_eq!(addr.slot(2), Some(Some(&b"hi"[..])), "bytes slot");
    assert_eq!(addr.slot(3), None, "omitted index");

    let prefix = ArrayAddress::new(vec![None, Some(vec![])]);
    assert!(empty.is_prefix_of(&addr));
    assert!(prefix.is_prefix_of(&addr));
    assert!(addr.is_prefix_of(&addr));
    assert!(!addr.is_prefix_of(&prefix));
    assert!(prefix < addr);
}

#[test]
fn array_address_binary_and_uri_roundtrip_table() {
    let rows: &[(&str, Vec<Option<Vec<u8>>>, &str)] = &[
        ("empty", vec![], ""),
        ("single null", vec![None], "~"),
        ("single empty bytes", vec![Some(vec![])], "b."),
        (
            "mixed null and bytes with slash and unreserved",
            vec![None, Some(b"a/b".to_vec()), Some(b"~-_.".to_vec())],
            "~/b.a%2Fb/b.~-_.",
        ),
        (
            "binary high bytes percent-encoded uppercase",
            vec![Some(vec![0x00, 0x7f, 0x80, 0xff])],
            "b.%00%7F%80%FF",
        ),
    ];

    for (note, slots, exp_uri) in rows {
        let addr = ArrayAddress::new(slots.clone());
        let encoded = addr.encode();
        assert_eq!(encoded.len(), addr.encoded_len(), "{note}: encoded_len");
        assert_eq!(encoded[0], FORMAT_VERSION, "{note}: version byte");
        assert_eq!(
            ArrayAddress::decode(&encoded),
            Ok(addr.clone()),
            "{note}: binary roundtrip"
        );

        let uri = addr.to_uri_tokens();
        assert_eq!(uri, *exp_uri, "{note}: to_uri_tokens");
        assert_eq!(addr.to_string(), *exp_uri, "{note}: Display");
        assert_eq!(
            ArrayAddress::from_uri_tokens(&uri),
            Ok(addr.clone()),
            "{note}: from_uri_tokens"
        );
        assert_eq!(uri.parse::<ArrayAddress>(), Ok(addr), "{note}: FromStr");
    }

    // Lowercase percent escape is accepted on input and re-encodes uppercase.
    let parsed = ArrayAddress::from_uri_tokens("b.%2f").expect("lowercase %2f accepted");
    assert_eq!(parsed.to_uri_tokens(), "b.%2F");
}

#[test]
fn array_address_fail_closed_decode_error_table() {
    let valid_empty = ArrayAddress::empty().encode();
    let mut trailing = valid_empty.clone();
    trailing.push(0x00);

    let mut bad_tag = vec![FORMAT_VERSION];
    bad_tag.extend_from_slice(&1u64.to_be_bytes());
    bad_tag.push(0x02);

    let mut truncated_count = vec![FORMAT_VERSION];
    truncated_count.extend_from_slice(&5u64.to_be_bytes());

    let binary_cases: &[(&str, Vec<u8>, DecodeError)] = &[
        ("empty bytes", vec![], DecodeError::Truncated),
        (
            "bad version 0x02",
            vec![0x02, 0, 0, 0, 0, 0, 0, 0, 0],
            DecodeError::BadVersion(0x02),
        ),
        (
            "count exceeds remaining",
            truncated_count,
            DecodeError::Truncated,
        ),
        (
            "unknown slot tag 0x02",
            bad_tag,
            DecodeError::UnknownTag(0x02),
        ),
        ("trailing byte", trailing, DecodeError::TrailingBytes),
    ];

    for (note, bytes, expected) in binary_cases {
        assert_eq!(ArrayAddress::decode(bytes), Err(expected.clone()), "{note}");
    }

    let uri_cases: &[(&str, &str, DecodeError)] = &[
        ("missing b. prefix", "abc", DecodeError::BadToken),
        ("empty token between slashes", "~/", DecodeError::BadToken),
        (
            "truncated percent escape",
            "b.%2",
            DecodeError::BadPercentEscape,
        ),
        (
            "non-hex percent escape",
            "b.%ZZ",
            DecodeError::BadPercentEscape,
        ),
    ];

    for (note, text, expected) in uri_cases {
        assert_eq!(
            ArrayAddress::from_uri_tokens(text),
            Err(expected.clone()),
            "{note}"
        );
    }
}
