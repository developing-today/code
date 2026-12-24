#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::sidecar_migration::{
    LegacySourceView, MigrationError, legacy_source_digest, parse_legacy,
};

#[test]
fn sidecar_migration_verifies_double_read_and_digest_attestation() {
    let raw = br#"{"version":1,"tags":[]}"#;
    let doc = parse_legacy(raw).unwrap();
    assert!(doc.tags.is_empty());

    let digest = legacy_source_digest(raw);
    let view = LegacySourceView::from_double_read(raw, raw).unwrap();
    assert_eq!(view.source_digest(), digest);
    assert!(view.doc().tags.is_empty());

    let attested = LegacySourceView::attested(raw, &digest).unwrap();
    assert_eq!(attested.source_digest(), digest);

    let mismatch =
        LegacySourceView::from_double_read(raw, br#"{"version":2,"tags":[]}"#).unwrap_err();
    assert!(matches!(
        mismatch,
        MigrationError::InconsistentReads {
            first: _,
            second: _
        }
    ));
    assert!(!mismatch.class().is_empty());

    let bad_digest = LegacySourceView::attested(raw, &[0u8; 32]).unwrap_err();
    assert!(matches!(bad_digest, MigrationError::DigestMismatch { .. }));
}
