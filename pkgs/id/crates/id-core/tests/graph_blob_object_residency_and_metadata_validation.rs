#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobMetadata, BlobObjectError, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, MAX_BAO_CHUNK_LOG, MAX_BLOB_BYTE_LEN, SpriteGrid,
};

fn scoped(items: &[&str]) -> BlobResidencyScope {
    BlobResidencyScope::Scoped {
        jurisdictions: items
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

fn sample_blob() -> BlobObjectV1 {
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([1u8; 32]),
        content_id: raw_content_id(b"hello blob"),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: 10,
        media_type: "image/png".to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    }
}

#[test]
fn residency_scope_validation_and_respects_source() {
    assert!(BlobResidencyScope::Unscoped.validate().is_ok());
    let eu_us = scoped(&["eu-west", "us-east"]);
    let eu = scoped(&["eu-west"]);
    let ap = scoped(&["ap-south"]);

    assert!(eu_us.validate().is_ok());
    assert!(eu.respects_source(&BlobResidencyScope::Unscoped));
    assert!(!BlobResidencyScope::Unscoped.respects_source(&eu));
    assert!(eu.respects_source(&eu_us));
    assert!(!eu_us.respects_source(&eu));
    assert!(!ap.respects_source(&eu_us));

    let empty = scoped(&[]);
    assert!(matches!(
        empty.validate(),
        Err(BlobObjectError::InvalidField {
            field: "residency_scope.jurisdictions",
            ..
        })
    ));

    let bad_label = scoped(&["EU WEST"]);
    assert!(matches!(
        bad_label.validate(),
        Err(BlobObjectError::InvalidField {
            field: "residency_scope.jurisdictions",
            ..
        })
    ));
}

#[test]
fn blob_object_validate_enforces_chunk_log_byte_len_mime_and_metadata() {
    let mut blob = sample_blob();
    assert!(blob.validate().is_ok());

    blob.bao_chunk_log = MAX_BAO_CHUNK_LOG + 1;
    assert!(matches!(
        blob.validate(),
        Err(BlobObjectError::InvalidField {
            field: "bao_chunk_log",
            ..
        })
    ));
    blob.bao_chunk_log = DEFAULT_BAO_CHUNK_LOG;

    blob.byte_len = MAX_BLOB_BYTE_LEN + 1;
    assert!(matches!(
        blob.validate(),
        Err(BlobObjectError::InvalidField {
            field: "byte_len",
            ..
        })
    ));
    blob.byte_len = 10;

    blob.media_type = "not-a-mime".to_owned();
    assert!(matches!(
        blob.validate(),
        Err(BlobObjectError::InvalidField { .. })
    ));
    blob.media_type = "image/png".to_owned();

    blob.metadata = Some(BlobMetadata {
        codec: Some(String::new()),
        ..BlobMetadata::default()
    });
    assert!(matches!(
        blob.validate(),
        Err(BlobObjectError::InvalidField {
            field: "metadata.codec",
            ..
        })
    ));

    blob.metadata = Some(BlobMetadata {
        sprite_grid: Some(SpriteGrid {
            columns: 0,
            rows: 2,
            tile_width: 64,
            tile_height: 64,
        }),
        ..BlobMetadata::default()
    });
    assert!(matches!(
        blob.validate(),
        Err(BlobObjectError::InvalidField {
            field: "metadata.sprite_grid",
            ..
        })
    ));

    blob.metadata = Some(BlobMetadata {
        width: Some(1280),
        height: Some(720),
        duration_ms: Some(5000),
        codec: Some("av01".to_owned()),
        sprite_grid: Some(SpriteGrid {
            columns: 4,
            rows: 2,
            tile_width: 160,
            tile_height: 90,
        }),
        sha256_export: Some([0xABu8; 32]),
    });
    assert!(blob.validate().is_ok());
}
