#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::content_id::ContentIdError;
use id_core::id_shape::{HashProfile, IdShape, IdShapeError};

#[test]
fn content_id_error_classes_display_and_from_conversions_are_stable() {
    let mismatch = ContentIdError::ProfileMismatch {
        expected: HashProfile::RawBlake3_256,
        found: HashProfile::AtlasChunkSha256Utf8,
    };
    assert_eq!(mismatch.class(), "profile_mismatch");
    let msg = mismatch.to_string();
    assert!(msg.contains("atlas-chunk-sha256-utf8"));
    assert!(msg.contains("raw-blake3-256"));
    assert!((&mismatch as &dyn Error).source().is_none());

    let unsupported_profile = ContentIdError::from(IdShapeError::UnsupportedProfile {
        profile: "other".to_owned(),
    });
    assert_eq!(unsupported_profile.class(), "unsupported_profile");

    let unsupported_shape = ContentIdError::from(IdShapeError::UnsupportedShape { tag: 99 });
    assert_eq!(unsupported_shape.class(), "unsupported_shape");

    let unsupported_version = ContentIdError::from(IdShapeError::UnsupportedVersion {
        shape: IdShape::Content,
        version: 2,
    });
    assert_eq!(unsupported_version.class(), "unsupported_shape");

    let resource_limit = ContentIdError::from(IdShapeError::ResourceLimit {
        limit: "encoded_bytes",
        actual: 2_000_000,
    });
    assert_eq!(resource_limit.class(), "resource_limit");

    let malformed = ContentIdError::from(IdShapeError::Malformed {
        detail: "bad".to_owned(),
    });
    assert_eq!(malformed.class(), "malformed");
}
