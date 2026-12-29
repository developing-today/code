//! Core content-addressing and profile-boundary integration tests for
//! `id_core::content_id` covering Iroh BLAKE3-256 compatibility, raw byte
//! verification, legacy/profiled text formatting, and profile-mismatch errors.
//!
//! Refs #3447.

use id_core::content_id::{
    ContentIdError, ContentTextForm, IROH_BASE32_LEN, IROH_HEX_LEN, IROH_PROFILE,
    format_content_text, from_iroh_hash, is_iroh_compatible, raw_content_id, to_iroh_hash,
    to_legacy_bytes, verify_raw_bytes,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile, IdShapeError};

#[test]
fn raw_content_id_verifies_bytes_and_roundtrips_iroh_hash_and_text_forms()
-> Result<(), ContentIdError> {
    assert_eq!(IROH_PROFILE, HashProfile::RawBlake3_256);
    assert_eq!(IROH_HEX_LEN, 64);
    assert_eq!(IROH_BASE32_LEN, 52);

    assert_eq!(ContentTextForm::Profiled.as_str(), "profiled");
    assert!(ContentTextForm::Profiled.is_profiled());
    assert!(!ContentTextForm::Profiled.is_iroh_legacy());
    assert_eq!(ContentTextForm::IrohLegacy.as_str(), "iroh_legacy");
    assert!(ContentTextForm::IrohLegacy.is_iroh_legacy());
    assert!(!ContentTextForm::IrohLegacy.is_profiled());

    let payload = b"unified-core-content-address-bytes";
    let id = raw_content_id(payload);
    assert!(is_iroh_compatible(&id));
    assert_eq!(verify_raw_bytes(&id, payload)?, true);
    assert_eq!(verify_raw_bytes(&id, b"mutated-bytes")?, false);

    let hash = to_iroh_hash(&id)?;
    assert_eq!(from_iroh_hash(&hash), id);

    let legacy_bytes = to_legacy_bytes(&id)?;
    assert_eq!(legacy_bytes, *id.digest());

    let legacy_text = format_content_text(&id, ContentTextForm::IrohLegacy)?;
    assert_eq!(legacy_text.len(), IROH_HEX_LEN);

    let profiled_text = format_content_text(&id, ContentTextForm::Profiled)?;
    assert!(profiled_text.starts_with("content/raw-blake3-256."));
    assert!(profiled_text.ends_with(&legacy_text));
    Ok(())
}

#[test]
fn non_iroh_profile_refuses_legacy_conversion_and_classifies_errors() {
    let atlas = ContentId::new(HashProfile::AtlasChunkSha256Utf8, [0x42; DIGEST_BYTES]);
    assert!(!is_iroh_compatible(&atlas));

    let verify_err = verify_raw_bytes(&atlas, b"payload");
    assert!(verify_err.is_err());
    if let Err(err) = verify_err {
        assert!(err.is_profile_mismatch());
        assert!(!err.is_shape_error());
        assert_eq!(err.class(), "profile_mismatch");
    }

    assert!(to_iroh_hash(&atlas).is_err());
    assert!(to_legacy_bytes(&atlas).is_err());
    assert!(format_content_text(&atlas, ContentTextForm::IrohLegacy).is_err());

    let shape_err = ContentIdError::from(IdShapeError::Malformed {
        detail: "invalid-shape".to_owned(),
    });
    assert!(shape_err.is_shape_error());
    assert!(!shape_err.is_profile_mismatch());
}
