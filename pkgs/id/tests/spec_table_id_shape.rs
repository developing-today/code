#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `id_shape` tagged sum, binary/text canonical codecs,
//! policy gating, and fail-closed error classes (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/id_shape.rs`:
//! - Constants: `ID_SHAPE_VERSION = 1`, `DIGEST_BYTES = 32`, `MAX_ARRAY_SLOTS = 1024`,
//!   `MAX_SLOT_BYTES = 65_536`, `MAX_DERIVED_PAYLOAD_BYTES = 65_536`,
//!   `MAX_ENCODED_BYTES = 1 << 20`.
//! - `Id` tagged sum (`Content`, `Array`, `Derived`) round-trips canonically through both
//!   binary (`to_bytes`/`parse_bytes`) and text (`to_text`/`parse_text`) encodings.
//! - Unknown shape tags, unsupported versions, excluded profiles, unknown derived kinds,
//!   non-UTF-8 `DerivedKind::Name` payloads, trailing bytes, and over-limit slots all reject
//!   with typed `IdShapeError` variants.

use id_core::id_shape::{
    ArrayId, ContentId, DIGEST_BYTES, DerivedId, DerivedKind, HashProfile, ID_SHAPE_VERSION, Id,
    IdShape, IdShapeError, MAX_ARRAY_SLOTS, MAX_DERIVED_PAYLOAD_BYTES, MAX_ENCODED_BYTES,
    MAX_SLOT_BYTES, ParsePolicy, format_id, parse_id_bytes, parse_id_text,
};

#[test]
fn spec_table_id_shape_constants_tags_and_tokens() {
    assert_eq!(ID_SHAPE_VERSION, 1);
    assert_eq!(DIGEST_BYTES, 32);
    assert_eq!(MAX_ARRAY_SLOTS, 1024);
    assert_eq!(MAX_SLOT_BYTES, 65_536);
    assert_eq!(MAX_DERIVED_PAYLOAD_BYTES, 65_536);
    assert_eq!(MAX_ENCODED_BYTES, 1 << 20);

    assert_eq!(IdShape::Content.tag(), 0x01);
    assert_eq!(IdShape::Array.tag(), 0x02);
    assert_eq!(IdShape::Derived.tag(), 0x03);
    assert_eq!(IdShape::Content.token(), "content");
    assert_eq!(IdShape::Array.token(), "array");
    assert_eq!(IdShape::Derived.token(), "derived");

    assert_eq!(HashProfile::ALL.len(), 2);
    for p in HashProfile::ALL {
        assert_eq!(HashProfile::from_token(p.token()), Some(p));
        assert_eq!(p.to_string(), p.token());
    }
    assert_eq!(HashProfile::from_token("RAW-BLAKE3-256"), None);

    for (kind, tok, tag) in [
        (DerivedKind::Name, "name", 0x01),
        (DerivedKind::Numeric, "numeric", 0x02),
        (DerivedKind::Stream, "stream", 0x03),
        (DerivedKind::SignedWorld, "signed-world", 0x04),
    ] {
        assert_eq!(kind.token(), tok);
        assert_eq!(kind.tag(), tag);
        assert_eq!(DerivedKind::from_token(tok), Some(kind));
    }
    assert_eq!(DerivedKind::from_token("unknown"), None);
}

#[test]
fn spec_table_id_shape_canonical_binary_and_text_roundtrips() {
    let content = ContentId::of_bytes(HashProfile::RawBlake3_256, b"shape test").unwrap();
    content.verify(b"shape test").unwrap();
    assert_eq!(content.verify(b"other"), Err(IdShapeError::DigestMismatch));

    let array = ArrayId::new(vec![None, Some(vec![]), Some(b"slot-2".to_vec())]).unwrap();
    assert_eq!(array.slots().len(), 3);

    let derived = DerivedId::new(DerivedKind::Name, b"worlds/alpha".to_vec()).unwrap();
    assert_eq!(derived.kind(), DerivedKind::Name);
    assert_eq!(derived.payload(), b"worlds/alpha");

    for id in [Id::Content(content), Id::Array(array), Id::Derived(derived)] {
        assert_eq!(id.version(), ID_SHAPE_VERSION);
        let bin = id.to_bytes();
        assert_eq!(Id::parse_bytes(&bin).unwrap(), id);
        assert_eq!(parse_id_bytes(&bin, ParsePolicy::ALL).unwrap(), id);

        let txt = id.to_text();
        assert_eq!(format_id(&id), txt);
        assert_eq!(Id::parse_text(&txt).unwrap(), id);
        assert_eq!(parse_id_text(&txt, ParsePolicy::ALL).unwrap(), id);
    }
}

#[test]
fn spec_table_id_shape_fail_closed_rejections() {
    // Unknown shape tag
    assert_eq!(
        Id::parse_bytes(&[0x7F, ID_SHAPE_VERSION]),
        Err(IdShapeError::UnsupportedShape { tag: 0x7F })
    );

    // Unsupported version byte
    assert_eq!(
        Id::parse_bytes(&[IdShape::Content.tag(), 2]),
        Err(IdShapeError::UnsupportedVersion {
            shape: IdShape::Content,
            version: 2,
        })
    );

    // Policy exclusion rejects AtlasChunkSha256Utf8
    let atlas =
        Id::Content(ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, b"abc").unwrap());
    let only_raw = ParsePolicy::only(HashProfile::RawBlake3_256);
    assert!(matches!(
        Id::parse_bytes_with(&atlas.to_bytes(), only_raw),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));
    assert!(matches!(
        Id::parse_text_with(&atlas.to_text(), only_raw),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));

    // Trailing byte on binary encoding rejected as Malformed
    let mut trailing = atlas.to_bytes();
    trailing.push(0x00);
    assert!(matches!(
        Id::parse_bytes(&trailing),
        Err(IdShapeError::Malformed { .. })
    ));

    // Non-UTF-8 Name derived payload rejected
    assert!(matches!(
        DerivedId::new(DerivedKind::Name, vec![0xFF, 0xFE]),
        Err(IdShapeError::Malformed { .. })
    ));

    // Over-limit array slot count rejected
    let too_many_slots = vec![None; MAX_ARRAY_SLOTS + 1];
    assert!(matches!(
        ArrayId::new(too_many_slots),
        Err(IdShapeError::ResourceLimit { .. })
    ));
}
