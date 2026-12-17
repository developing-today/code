#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::blob_object::{
    BLOB_OBJECT_DOMAIN, BLOB_OBJECT_SCHEMA, BlobEncryptionProfile, CAPTION_FOR_NAME,
    DEFAULT_BAO_CHUNK_LOG, DERIVES_FROM_NAME, LOGICAL_BLOB_TERM_TAG, LogicalBlobId,
    MAX_BAO_CHUNK_LOG, MAX_BLOB_BYTE_LEN, MAX_MEDIA_TYPE_BYTES, THUMBNAIL_OF_NAME,
    caption_for_predicate, derives_from_predicate, thumbnail_of_predicate,
};
use id_core::graph::term::Term;
use id_core::graph::version::RELATION_NAME_TAG;

#[test]
fn blob_object_constants_and_predicates_match_contract() {
    assert_eq!(BLOB_OBJECT_SCHEMA, "id.blob/v1");
    assert_eq!(BLOB_OBJECT_DOMAIN, "id/blob-object");
    assert_eq!(DEFAULT_BAO_CHUNK_LOG, 4);
    assert_eq!(MAX_BAO_CHUNK_LOG, 16);
    assert_eq!(MAX_BLOB_BYTE_LEN, 1 << 30);
    assert_eq!(MAX_MEDIA_TYPE_BYTES, 128);
    assert_eq!(LOGICAL_BLOB_TERM_TAG, 2);

    assert_eq!(
        derives_from_predicate(),
        Term::typed(RELATION_NAME_TAG, DERIVES_FROM_NAME.to_vec())
    );
    assert_eq!(
        thumbnail_of_predicate(),
        Term::typed(RELATION_NAME_TAG, THUMBNAIL_OF_NAME.to_vec())
    );
    assert_eq!(
        caption_for_predicate(),
        Term::typed(RELATION_NAME_TAG, CAPTION_FOR_NAME.to_vec())
    );
}

#[test]
fn logical_blob_id_roundtrips_bytes_and_term() {
    let raw = [0x42u8; 32];
    let id = LogicalBlobId::new(raw);
    assert_eq!(id.as_bytes(), &raw);
    assert_eq!(
        id.to_term(),
        Term::typed(LOGICAL_BLOB_TERM_TAG, raw.to_vec())
    );
}

#[test]
fn encryption_profile_ranks_and_respects_source_rules() {
    let plain = BlobEncryptionProfile::Plaintext;
    let aead_1 = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };
    let aead_2 = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 };
    let e2ee_3 = BlobEncryptionProfile::GroupE2ee { group_epoch: 3 };
    let e2ee_4 = BlobEncryptionProfile::GroupE2ee { group_epoch: 4 };

    assert!(plain.is_plaintext());
    assert!(!aead_1.is_plaintext());
    assert!(!e2ee_3.is_plaintext());

    assert_eq!(plain.confidentiality_rank(), 0);
    assert_eq!(aead_1.confidentiality_rank(), 1);
    assert_eq!(e2ee_3.confidentiality_rank(), 2);

    assert!(plain.respects_source(plain));
    assert!(aead_1.respects_source(plain));
    assert!(e2ee_3.respects_source(aead_2));
    assert!(!plain.respects_source(aead_1));
    assert!(!aead_2.respects_source(e2ee_3));

    assert!(aead_2.respects_source(aead_1));
    assert!(aead_1.respects_source(aead_1));
    assert!(!aead_1.respects_source(aead_2));

    assert!(e2ee_4.respects_source(e2ee_3));
    assert!(!e2ee_3.respects_source(e2ee_4));
}
