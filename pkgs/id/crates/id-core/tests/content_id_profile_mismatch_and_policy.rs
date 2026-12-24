#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::content_id::{
    ContentIdError, ContentTextForm, IROH_PROFILE, format_content_text, parse_content_text,
    parse_legacy_bytes, to_iroh_hash, to_legacy_bytes,
};
use id_core::id_shape::{ContentId, HashProfile, IdShapeError, ParsePolicy};

#[test]
fn non_iroh_profile_fails_with_profile_mismatch_on_all_iroh_conversions() {
    let atlas = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, b"chunk").unwrap();
    let expected = ContentIdError::ProfileMismatch {
        expected: IROH_PROFILE,
        found: HashProfile::AtlasChunkSha256Utf8,
    };

    assert_eq!(to_iroh_hash(&atlas), Err(expected.clone()));
    assert_eq!(to_legacy_bytes(&atlas), Err(expected.clone()));
    assert_eq!(
        format_content_text(&atlas, ContentTextForm::IrohLegacy),
        Err(expected)
    );
}

#[test]
fn policy_excluding_raw_blake3_rejects_legacy_bytes_and_legacy_text() {
    let atlas_only = ParsePolicy::only(HashProfile::AtlasChunkSha256Utf8);
    let expected = ContentIdError::Shape(IdShapeError::UnsupportedProfile {
        profile: IROH_PROFILE.token().to_owned(),
    });

    assert_eq!(
        parse_legacy_bytes(&[0u8; 32], atlas_only),
        Err(expected.clone())
    );
    let zero_hex = "0".repeat(64);
    assert_eq!(
        parse_content_text(&zero_hex, ContentTextForm::IrohLegacy, atlas_only),
        Err(expected)
    );
}
