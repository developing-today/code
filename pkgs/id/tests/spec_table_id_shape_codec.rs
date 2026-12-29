//! Spec-derived test table: ID shape encoding/decoding (text <-> binary forms,
//! profile separation, and strict refusal taxonomy).
//!
//! Workstream: #20793 (Epic #20785; Refs #10192).
//! Source contract: `pkgs/id/crates/id-core/src/id_shape.rs:16-73, 80-108, 125-213, 249-343, 592-650`.
//!
//! Coverage statement:
//! - Covered: canonical binary encoding & decoding for all 3 shapes (`Content`, `Array`,
//!   `Derived`), exact text <-> binary bijection for all 2 `HashProfile`s and all 4
//!   `DerivedKind`s, `ParsePolicy` profile separation, and strict refusal variants
//!   (`UnsupportedShape`, `UnsupportedVersion`, `UnsupportedProfile`, `UnsupportedDerivedKind`,
//!   `Malformed`).
//! - Not covered: maximum resource-limit allocations (`MAX_ARRAY_SLOTS + 1`, `MAX_SLOT_BYTES + 1`,
//!   `MAX_ENCODED_BYTES + 1`) and `id_uri` transport syntax (#9117).
//!
//! ABI boundary note: host-side Rust spec-table test exercising `id_core::id_shape`
//! strictly above the Plaza guest ABI v1 boundary (`pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`); declares no FFI exports or Roc shims.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_shape::{
    ArrayId, ContentId, DerivedId, DerivedKind, HashProfile, ID_SHAPE_VERSION, Id, IdShape,
    IdShapeError, ParsePolicy, format_id, parse_id_bytes, parse_id_text,
};

const ZERO_DIGEST: [u8; 32] = [0x00; 32];
const ZERO_HEX: &str = "0000000000000000000000000000000000000000000000000000000000000000";

const AA_DIGEST: [u8; 32] = [0xaa; 32];
const AA_HEX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn spec_table_id_shape_canonical_binary_and_text_bijection() {
    let mut raw_content_bytes = vec![0x01, ID_SHAPE_VERSION, 0x01];
    raw_content_bytes.extend_from_slice(&ZERO_DIGEST);

    let mut atlas_content_bytes = vec![0x01, ID_SHAPE_VERSION, 0x02];
    atlas_content_bytes.extend_from_slice(&AA_DIGEST);

    // Table: (row_id, constructed Id, expected canonical bytes, expected canonical text, contract_ref)
    let table: Vec<(&str, Id, Vec<u8>, String, &str)> = vec![
        (
            "content_raw_blake3_zero_digest",
            Id::Content(ContentId::new(HashProfile::RawBlake3_256, ZERO_DIGEST)),
            raw_content_bytes,
            format!("content/raw-blake3-256.{ZERO_HEX}"),
            "id_shape.rs:28-33, 51-52",
        ),
        (
            "content_atlas_sha256_aa_digest",
            Id::Content(ContentId::new(HashProfile::AtlasChunkSha256Utf8, AA_DIGEST)),
            atlas_content_bytes,
            format!("content/atlas-chunk-sha256-utf8.{AA_HEX}"),
            "id_shape.rs:28-33, 51-52",
        ),
        (
            "array_empty_zero_slots",
            Id::Array(ArrayId::new(vec![]).unwrap()),
            vec![0x02, ID_SHAPE_VERSION, 0x00, 0x00, 0x00, 0x00],
            "array".to_string(),
            "id_shape.rs:34-35, 52-54",
        ),
        (
            "array_single_null_slot",
            Id::Array(ArrayId::new(vec![None]).unwrap()),
            vec![0x02, ID_SHAPE_VERSION, 0x01, 0x00, 0x00, 0x00, 0x00],
            "array/~".to_string(),
            "id_shape.rs:34-35, 53, 430",
        ),
        (
            "array_single_empty_bytes_slot",
            Id::Array(ArrayId::new(vec![Some(vec![])]).unwrap()),
            vec![
                0x02,
                ID_SHAPE_VERSION,
                0x01,
                0x00,
                0x00,
                0x00,
                0x01,
                0x00,
                0x00,
                0x00,
                0x00,
            ],
            "array/b.".to_string(),
            "id_shape.rs:34-35, 53-54, 430",
        ),
        (
            "array_mixed_null_and_percent_escaped_bytes",
            Id::Array(ArrayId::new(vec![None, Some(vec![0x00, 0x20, 0x25, b'a'])]).unwrap()),
            vec![
                0x02,
                ID_SHAPE_VERSION,
                0x02,
                0x00,
                0x00,
                0x00,
                0x00,
                0x01,
                0x04,
                0x00,
                0x00,
                0x00,
                0x00,
                0x20,
                0x25,
                b'a',
            ],
            "array/~/b.%00%20%25a".to_string(),
            "id_shape.rs:34-35, 53-56",
        ),
        (
            "derived_name_utf8",
            Id::Derived(DerivedId::new(DerivedKind::Name, b"docs/spec".to_vec()).unwrap()),
            vec![
                0x03,
                ID_SHAPE_VERSION,
                0x01,
                0x09,
                0x00,
                0x00,
                0x00,
                b'd',
                b'o',
                b'c',
                b's',
                b'/',
                b's',
                b'p',
                b'e',
                b'c',
            ],
            "derived/name/v1.646f63732f73706563".to_string(),
            "id_shape.rs:36-38, 56-59, 488",
        ),
        (
            "derived_numeric_bytes",
            Id::Derived(DerivedId::new(DerivedKind::Numeric, vec![0x00, 0x01]).unwrap()),
            vec![
                0x03,
                ID_SHAPE_VERSION,
                0x02,
                0x02,
                0x00,
                0x00,
                0x00,
                0x00,
                0x01,
            ],
            "derived/numeric/v1.0001".to_string(),
            "id_shape.rs:36-38, 56-59, 489",
        ),
        (
            "derived_stream_bytes",
            Id::Derived(DerivedId::new(DerivedKind::Stream, vec![0xde, 0xad]).unwrap()),
            vec![
                0x03,
                ID_SHAPE_VERSION,
                0x03,
                0x02,
                0x00,
                0x00,
                0x00,
                0xde,
                0xad,
            ],
            "derived/stream/v1.dead".to_string(),
            "id_shape.rs:36-38, 56-59, 490",
        ),
        (
            "derived_signed_world_bytes",
            Id::Derived(DerivedId::new(DerivedKind::SignedWorld, vec![0xca, 0xfe]).unwrap()),
            vec![
                0x03,
                ID_SHAPE_VERSION,
                0x04,
                0x02,
                0x00,
                0x00,
                0x00,
                0xca,
                0xfe,
            ],
            "derived/signed-world/v1.cafe".to_string(),
            "id_shape.rs:36-38, 56-59, 491",
        ),
    ];

    for (row_id, id, expected_bytes, expected_text, contract_ref) in &table {
        assert_eq!(
            id.to_bytes(),
            *expected_bytes,
            "{row_id} ({contract_ref}): binary encoding mismatch"
        );
        assert_eq!(
            format_id(id),
            *expected_text,
            "{row_id} ({contract_ref}): text encoding mismatch"
        );
        assert_eq!(
            parse_id_bytes(expected_bytes, ParsePolicy::ALL).unwrap(),
            *id,
            "{row_id} ({contract_ref}): binary decode mismatch"
        );
        assert_eq!(
            parse_id_text(expected_text, ParsePolicy::ALL).unwrap(),
            *id,
            "{row_id} ({contract_ref}): text decode mismatch"
        );
    }
}

#[test]
fn spec_table_id_shape_profile_separation_and_refusals() {
    let raw_text = format!("content/raw-blake3-256.{ZERO_HEX}");
    let atlas_text = format!("content/atlas-chunk-sha256-utf8.{ZERO_HEX}");

    // ParsePolicy::only enforces strict profile separation (id_shape.rs:245-284).
    let only_raw = ParsePolicy::only(HashProfile::RawBlake3_256);
    let only_atlas = ParsePolicy::only(HashProfile::AtlasChunkSha256Utf8);
    assert!(parse_id_text(&raw_text, only_raw).is_ok());
    assert!(matches!(
        parse_id_text(&atlas_text, only_raw),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));
    assert!(parse_id_text(&atlas_text, only_atlas).is_ok());
    assert!(matches!(
        parse_id_text(&raw_text, only_atlas),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));

    // Binary refusal table: (row_id, raw bytes, expected error)
    let mut bad_profile_bytes = vec![0x01, ID_SHAPE_VERSION, 0x03];
    bad_profile_bytes.extend_from_slice(&ZERO_DIGEST);

    let mut trailing_content = vec![0x01, ID_SHAPE_VERSION, 0x01];
    trailing_content.extend_from_slice(&ZERO_DIGEST);
    trailing_content.push(0x00);

    let bin_refusals: Vec<(&str, Vec<u8>, IdShapeError)> = vec![
        (
            "unknown_shape_tag_0x00",
            vec![0x00, ID_SHAPE_VERSION],
            IdShapeError::UnsupportedShape { tag: 0x00 },
        ),
        (
            "unknown_shape_tag_0x04",
            vec![0x04, ID_SHAPE_VERSION],
            IdShapeError::UnsupportedShape { tag: 0x04 },
        ),
        (
            "unknown_content_version_2",
            vec![0x01, 0x02],
            IdShapeError::UnsupportedVersion {
                shape: IdShape::Content,
                version: 2,
            },
        ),
        (
            "unknown_array_version_0",
            vec![0x02, 0x00],
            IdShapeError::UnsupportedVersion {
                shape: IdShape::Array,
                version: 0,
            },
        ),
        (
            "unknown_derived_kind_0x05",
            vec![0x03, ID_SHAPE_VERSION, 0x05, 0x00, 0x00, 0x00, 0x00],
            IdShapeError::UnsupportedDerivedKind { tag: 0x05 },
        ),
    ];

    for (row_id, bytes, expected) in &bin_refusals {
        let got = parse_id_bytes(bytes, ParsePolicy::ALL).expect_err(row_id);
        assert_eq!(got, *expected, "{row_id} (id_shape.rs:20-23, 636-645)");
    }

    assert!(matches!(
        parse_id_bytes(&bad_profile_bytes, ParsePolicy::ALL),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));
    assert!(matches!(
        parse_id_bytes(&trailing_content, ParsePolicy::ALL),
        Err(IdShapeError::Malformed { .. })
    ));

    // Non-canonical text forms must reject as Malformed (id_shape.rs:51-59).
    let upper_hex = format!("content/raw-blake3-256.{}", "AA".repeat(32));
    for (row_id, bad_text) in [
        ("uppercase_content_hex", upper_hex.as_str()),
        ("lowercase_percent_escape", "array/b.%2f"),
        ("redundant_unreserved_escape", "array/b.%41"),
        ("unencoded_space_in_array", "array/b.hello world"),
    ] {
        let err = parse_id_text(bad_text, ParsePolicy::ALL).expect_err(row_id);
        assert!(
            matches!(err, IdShapeError::Malformed { .. }),
            "{row_id} expected Malformed, got {err:?}"
        );
    }
    assert_eq!(
        parse_id_text("derived/name/v2.61", ParsePolicy::ALL).expect_err("unknown_derived_version"),
        IdShapeError::UnsupportedVersion {
            shape: IdShape::Derived,
            version: 2,
        }
    );

    // DerivedKind::Name requires valid UTF-8 (id_shape.rs:553-555).
    assert!(matches!(
        DerivedId::new(DerivedKind::Name, vec![0xff, 0xfe]),
        Err(IdShapeError::Malformed { .. })
    ));
}
