#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobMetadata, BlobObjectError, BlobObjectV1, BlobResidencyScope,
    DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, SpriteGrid, open_blob_object,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};

#[test]
fn blob_object_cbor_roundtrip_and_verify_bytes() {
    let raw = b"immutable payload bytes";
    let blob = BlobObjectV1 {
        logical_id: LogicalBlobId::new([7u8; 32]),
        content_id: raw_content_id(raw),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: raw.len() as u64,
        media_type: "application/octet-stream".to_owned(),
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 3 },
        residency_scope: BlobResidencyScope::Scoped {
            jurisdictions: std::iter::once("eu-west".to_owned()).collect::<BTreeSet<_>>(),
        },
        metadata: Some(BlobMetadata {
            width: Some(640),
            height: Some(480),
            duration_ms: None,
            codec: Some("png".to_owned()),
            sprite_grid: Some(SpriteGrid {
                columns: 2,
                rows: 2,
                tile_width: 32,
                tile_height: 32,
            }),
            sha256_export: Some([0x11u8; 32]),
        }),
    };

    let encoded = blob.payload_bytes().unwrap();
    let decoded = BlobObjectV1::from_payload(&encoded).unwrap();
    assert_eq!(decoded, blob);

    assert!(blob.verify_bytes(raw).is_ok());
    assert!(matches!(
        blob.verify_bytes(b"short"),
        Err(BlobObjectError::PayloadLengthMismatch { declared, actual: 5 })
            if declared == raw.len() as u64
    ));
    let mut altered = raw.to_vec();
    altered[0] ^= 0xFF;
    assert!(matches!(
        blob.verify_bytes(&altered),
        Err(BlobObjectError::DigestMismatch)
    ));
}

#[test]
fn sign_and_open_blob_object_reject_wrong_domain_and_subject_mismatch() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let raw = b"signed blob data";
    let blob = BlobObjectV1 {
        logical_id: LogicalBlobId::new([3u8; 32]),
        content_id: raw_content_id(raw),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: raw.len() as u64,
        media_type: "text/plain".to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    };

    let opened = blob
        .sign(LogicalGraphId::new([2u8; 32]), "ctx", "signer-1", &key)
        .unwrap();
    assert_eq!(opened.blob, blob);

    let reopened = open_blob_object(opened.envelope.clone(), &ProfileDispatch::default()).unwrap();
    assert_eq!(reopened.id, opened.id);

    let payload = blob.payload_bytes().unwrap();
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap();
    let wrong_domain_body = Body {
        domain: "id/other-domain".to_owned(),
        context: "ctx".to_owned(),
        subject: Some(blob.content_id),
        graph: Some(LogicalGraphId::new([2u8; 32])),
        predecessor: None,
        signer_id: "signer-1".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: payload.len() as u64,
    };
    let wrong_domain_env = Envelope::sign(wrong_domain_body, payload.clone(), &key).unwrap();
    assert!(matches!(
        open_blob_object(wrong_domain_env, &ProfileDispatch::default()),
        Err(BlobObjectError::WrongDomain(d)) if d == "id/other-domain"
    ));

    let wrong_subject_body = Body {
        domain: id_core::graph::blob_object::BLOB_OBJECT_DOMAIN.to_owned(),
        context: "ctx".to_owned(),
        subject: Some(raw_content_id(b"different")),
        graph: Some(LogicalGraphId::new([2u8; 32])),
        predecessor: None,
        signer_id: "signer-1".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: payload.len() as u64,
    };
    let wrong_subject_env = Envelope::sign(wrong_subject_body, payload, &key).unwrap();
    assert!(matches!(
        open_blob_object(wrong_subject_env, &ProfileDispatch::default()),
        Err(BlobObjectError::InvalidField {
            field: "body.subject",
            ..
        })
    ));
}
