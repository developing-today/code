//! Spec-derived test table: `qr` ISO/IEC 18004 Alphanumeric alphabet,
//! D1 portable URI preparation and normalization, and deterministic
//! round-trip across matrix, ASCII, halfblock, and SVG renderers.
//!
//! Workstream: #20793 (Epic #20785).
//! Source contract: `pkgs/id/crates/id-core/src/qr.rs:18-315, 770-1070`.
//!
//! Coverage statement:
//! - Covered: `QUIET_ZONE`, `D1_PORTABLE_PREFIX`, `D1_MAX_VERSION`,
//!   `is_qr_alphanumeric` boundary cases, `prepare_d1_uri` prefix validation,
//!   query/fragment stripping, Alphanumeric vs Byte mode selection,
//!   `normalize_d1_uri` lowercasing vs passthrough, and deterministic
//!   round-trip through `encode` -> `decode_matrix`, `to_ascii` ->
//!   `decode_ascii`, `to_halfblock` -> `decode_halfblock`, and `to_svg` ->
//!   `decode_svg`.
//! - Not covered: physical camera distortion or damaged finder patterns.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::{
    D1_MAX_VERSION, D1_PORTABLE_PREFIX, QUIET_ZONE, decode_ascii, decode_halfblock, decode_matrix,
    decode_svg, encode, encode_d1_uri, is_qr_alphanumeric, normalize_d1_uri, prepare_d1_uri,
};

#[test]
fn spec_table_qr_alphanumeric_alphabet() {
    assert_eq!(QUIET_ZONE, 4);
    assert_eq!(D1_PORTABLE_PREFIX, "id://any/graph/v2/");
    assert_eq!(D1_MAX_VERSION, 10);

    let table: [(&str, &str, bool); 6] = [
        ("empty_false", "", false),
        (
            "uppercase_digits_punct",
            "ID://ANY/GRAPH/V2/0123456789$%*+-./:",
            true,
        ),
        ("lowercase_rejected", "id://any/graph/v2/abc", false),
        ("equals_rejected", "SET/K=V", false),
        ("comma_rejected", "A,B", false),
        ("space_allowed", "HELLO WORLD 42", true),
    ];

    for (label, input, expected) in table {
        assert_eq!(is_qr_alphanumeric(input), expected, "{label}");
    }
}

#[test]
fn spec_table_qr_d1_uri_prepare_and_normalize() {
    // Portable URI with query/fragment strips both and selects Alphanumeric mode.
    let (alnum_payload, use_alnum) =
        prepare_d1_uri("id://any/graph/v2/node/abc123?view=1#top").unwrap();
    assert_eq!(alnum_payload, "ID://ANY/GRAPH/V2/NODE/ABC123");
    assert!(use_alnum);

    // Portable URI containing '=' falls back to lowercase Byte mode.
    let (byte_payload, use_alnum_byte) = prepare_d1_uri("ID://ANY/GRAPH/V2/SET/K=V,A=B").unwrap();
    assert_eq!(byte_payload, "id://any/graph/v2/set/k=v,a=b");
    assert!(!use_alnum_byte);

    // Non-portable prefix is rejected.
    assert!(prepare_d1_uri("id://example.net/graph/v2/node/1").is_err());
    assert!(prepare_d1_uri("https://example.net/").is_err());

    // normalize_d1_uri lowercases portable URIs and passes other payloads unchanged.
    assert_eq!(
        normalize_d1_uri("ID://ANY/GRAPH/V2/NODE/ABC"),
        "id://any/graph/v2/node/abc"
    );
    assert_eq!(normalize_d1_uri("HelloWorld"), "HelloWorld");
}

#[test]
fn spec_table_qr_render_and_decode_round_trip() {
    for (label, payload) in [
        ("short_ascii", "HELLO-QR-42"),
        ("url_payload", "id://example.net/note/alpha"),
    ] {
        let matrix = encode(payload).unwrap();
        assert_eq!(matrix.modules.len(), matrix.size * matrix.size, "{label}");
        assert_eq!(
            decode_matrix(&matrix.modules, matrix.size).unwrap(),
            payload,
            "{label}: matrix round trip"
        );
        assert_eq!(
            decode_ascii(&matrix.to_ascii()).unwrap(),
            payload,
            "{label}: ascii round trip"
        );
        assert_eq!(
            decode_halfblock(&matrix.to_halfblock()).unwrap(),
            payload,
            "{label}: halfblock round trip"
        );
        assert_eq!(
            decode_svg(&matrix.to_svg()).unwrap(),
            payload,
            "{label}: svg round trip"
        );
    }

    // D1 portable URI encodes within D1_MAX_VERSION and normalizes back cleanly.
    let d1 = "id://any/graph/v2/node/0123456789abcdef";
    let d1_matrix = encode_d1_uri(d1).unwrap();
    assert!(d1_matrix.version <= D1_MAX_VERSION);
    let raw_decoded = decode_matrix(&d1_matrix.modules, d1_matrix.size).unwrap();
    assert_eq!(normalize_d1_uri(&raw_decoded), d1);
}
