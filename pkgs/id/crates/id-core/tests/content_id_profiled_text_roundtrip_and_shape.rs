#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::content_id::{
    ContentIdError, ContentTextForm, format_content_text, parse_content_text, raw_content_id,
};
use id_core::id_shape::{
    ArrayId, ContentId, HashProfile, Id, IdShape, IdShapeError, ParsePolicy,
};

#[test]
fn profiled_text_roundtrips_for_both_hash_profiles() {
    let raw_id = raw_content_id(b"profiled-raw");
    let raw_text = format_content_text(&raw_id, ContentTextForm::Profiled).unwrap();
    assert!(raw_text.starts_with("content/raw-blake3-256."));
    assert_eq!(
        parse_content_text(&raw_text, ContentTextForm::Profiled, ParsePolicy::ALL),
        Ok(raw_id)
    );

    let atlas_id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, b"utf8-chunk").unwrap();
    let atlas_text = format_content_text(&atlas_id, ContentTextForm::Profiled).unwrap();
    assert!(atlas_text.starts_with("content/atlas-chunk-sha256-utf8."));
    assert_eq!(
        parse_content_text(&atlas_text, ContentTextForm::Profiled, ParsePolicy::ALL),
        Ok(atlas_id)
    );
}

#[test]
fn profiled_parser_rejects_well_formed_non_content_id_shapes() {
    let array_text = Id::Array(ArrayId::new(vec![None]).unwrap()).to_text();
    let err = parse_content_text(&array_text, ContentTextForm::Profiled, ParsePolicy::ALL)
        .unwrap_err();
    assert_eq!(
        err,
        ContentIdError::Shape(IdShapeError::UnsupportedShape {
            tag: IdShape::Array.tag(),
        })
    );
    assert_eq!(err.class(), "unsupported_shape");
}
