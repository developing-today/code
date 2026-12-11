#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::presentation_asset::{AssetRefError, MAX_NAME_LEN, MAX_PARTS};

#[test]
fn asset_ref_error_display_messages_reference_limits_and_inputs() {
    let e1 = AssetRefError::InvalidName("Bad!".to_owned());
    let s1 = e1.to_string();
    assert!(s1.contains("Bad!"), "{s1}");
    assert!(s1.contains(&MAX_NAME_LEN.to_string()), "{s1}");
    assert!(e1.source().is_none());

    let e2 = AssetRefError::MissingRevision("hero".to_owned());
    let s2 = e2.to_string();
    assert!(s2.contains("hero"), "{s2}");
    assert!(s2.contains("@revision"), "{s2}");

    let e3 = AssetRefError::InvalidRevision("00".to_owned());
    let s3 = e3.to_string();
    assert!(s3.contains("00"), "{s3}");
    assert!(s3.contains("at least 1"), "{s3}");

    let e4 = AssetRefError::TooManyParts(MAX_PARTS + 1);
    let s4 = e4.to_string();
    assert!(s4.contains(&(MAX_PARTS + 1).to_string()), "{s4}");
    assert!(s4.contains(&MAX_PARTS.to_string()), "{s4}");
}
