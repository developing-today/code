//! Contract tests for `id_core::content_id` (#10227).

use id_core::content_id::{
    ContentIdError, ContentTextForm, IROH_HEX_LEN, IROH_PROFILE, format_content_text,
    from_iroh_hash, is_iroh_compatible, parse_content_text, parse_legacy_bytes, raw_content_id,
    to_iroh_hash, to_legacy_bytes, verify_raw_bytes,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile, ParsePolicy};

#[test]
fn raw_content_id_round_trips_through_profiled_and_iroh_legacy_forms() -> Result<(), ContentIdError>
{
    let payload = b"id-core content identity payload";
    let id = raw_content_id(payload);
    assert_eq!(id.profile(), IROH_PROFILE);
    assert!(is_iroh_compatible(&id));
    assert_eq!(verify_raw_bytes(&id, payload), Ok(true));
    assert_eq!(verify_raw_bytes(&id, b"mutated payload"), Ok(false));

    // Legacy 32-byte digest and iroh_blobs::Hash round-trips.
    let legacy = to_legacy_bytes(&id)?;
    assert_eq!(legacy, *id.digest());
    assert_eq!(parse_legacy_bytes(&legacy, ParsePolicy::ALL)?, id);
    let iroh_hash = to_iroh_hash(&id)?;
    assert_eq!(from_iroh_hash(&iroh_hash), id);

    // Profiled and IrohLegacy text round-trips.
    let profiled = format_content_text(&id, ContentTextForm::Profiled)?;
    assert!(profiled.starts_with("content/raw-blake3-256."));
    assert_eq!(
        parse_content_text(&profiled, ContentTextForm::Profiled, ParsePolicy::ALL)?,
        id
    );

    let iroh_text = format_content_text(&id, ContentTextForm::IrohLegacy)?;
    assert_eq!(iroh_text.len(), IROH_HEX_LEN);
    assert_eq!(
        parse_content_text(&iroh_text, ContentTextForm::IrohLegacy, ParsePolicy::ALL)?,
        id
    );

    Ok(())
}

#[test]
fn content_id_rejects_profile_mismatch_bad_lengths_and_disallowed_policies() {
    let atlas_id = ContentId::new(HashProfile::AtlasChunkSha256Utf8, [0x42; DIGEST_BYTES]);
    assert!(!is_iroh_compatible(&atlas_id));

    let mismatch = to_legacy_bytes(&atlas_id);
    assert!(matches!(
        mismatch,
        Err(ContentIdError::ProfileMismatch {
            expected: HashProfile::RawBlake3_256,
            found: HashProfile::AtlasChunkSha256Utf8,
        })
    ));
    if let Err(err) = mismatch {
        assert!(err.is_profile_mismatch());
        assert!(!err.is_shape_error());
        assert_eq!(err.class(), "profile_mismatch");
    }

    assert!(format_content_text(&atlas_id, ContentTextForm::IrohLegacy).is_err());
    assert!(verify_raw_bytes(&atlas_id, b"data").is_err());

    // Wrong byte length or non-64/52 legacy text fails closed without panicking.
    let short_bytes = parse_legacy_bytes(&[0u8; 31], ParsePolicy::ALL);
    assert!(
        short_bytes
            .as_ref()
            .is_err_and(|e| e.class() == "malformed")
    );

    let bad_len = parse_content_text("abcd", ContentTextForm::IrohLegacy, ParsePolicy::ALL);
    assert!(bad_len.as_ref().is_err_and(|e| e.class() == "malformed"));

    // Policy excluding raw-blake3-256 refuses legacy forms.
    let atlas_only = ParsePolicy::only(HashProfile::AtlasChunkSha256Utf8);
    let denied = parse_legacy_bytes(&[0u8; DIGEST_BYTES], atlas_only);
    assert!(
        denied
            .as_ref()
            .is_err_and(|e| e.class() == "unsupported_profile")
    );
}
