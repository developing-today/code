#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobObjectError, BlobObjectV1,
    BlobResidencyScope, DEFAULT_BAO_CHUNK_LOG, LogicalBlobId,
};

fn make_blob(enc: BlobEncryptionProfile, residency: BlobResidencyScope) -> BlobObjectV1 {
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([5u8; 32]),
        content_id: raw_content_id(b"same-content"),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: 12,
        media_type: "application/octet-stream".to_owned(),
        encryption: enc,
        residency_scope: residency,
        metadata: None,
    }
}

#[test]
fn deduplication_tiers_enforce_encryption_and_residency_rules() {
    let scoped_eu = BlobResidencyScope::Scoped {
        jurisdictions: std::iter::once("eu-west".to_owned()).collect::<BTreeSet<_>>(),
    };
    let plain_unscoped = make_blob(
        BlobEncryptionProfile::Plaintext,
        BlobResidencyScope::Unscoped,
    );
    let plain_scoped = make_blob(BlobEncryptionProfile::Plaintext, scoped_eu.clone());
    let aead_eu = make_blob(
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        scoped_eu,
    );

    assert!(
        BlobDeduplicationTier::LocalSingleUserPlaintext
            .validate_for_blob(&plain_unscoped)
            .is_ok()
    );
    assert!(matches!(
        BlobDeduplicationTier::LocalSingleUserPlaintext.validate_for_blob(&aead_eu),
        Err(BlobObjectError::DeduplicationPolicyViolation(_))
    ));

    assert!(
        BlobDeduplicationTier::PublicImmutablePlaintext
            .validate_for_blob(&plain_unscoped)
            .is_ok()
    );
    assert!(matches!(
        BlobDeduplicationTier::PublicImmutablePlaintext.validate_for_blob(&plain_scoped),
        Err(BlobObjectError::DeduplicationPolicyViolation(_))
    ));
    assert!(matches!(
        BlobDeduplicationTier::PublicImmutablePlaintext.validate_for_blob(&aead_eu),
        Err(BlobObjectError::DeduplicationPolicyViolation(_))
    ));

    let mt_eu = BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id: 1,
        jurisdiction: "eu-west".to_owned(),
    };
    let mt_us = BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id: 1,
        jurisdiction: "us-east".to_owned(),
    };
    let mt_bad = BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id: 1,
        jurisdiction: "INVALID SPACE".to_owned(),
    };

    assert!(mt_eu.validate_for_blob(&aead_eu).is_ok());
    assert!(matches!(
        mt_eu.validate_for_blob(&plain_unscoped),
        Err(BlobObjectError::DeduplicationPolicyViolation(_))
    ));
    assert!(matches!(
        mt_us.validate_for_blob(&aead_eu),
        Err(BlobObjectError::DeduplicationPolicyViolation(_))
    ));
    assert!(matches!(
        mt_bad.validate_for_blob(&aead_eu),
        Err(BlobObjectError::InvalidField {
            field: "dedup_tier.jurisdiction",
            ..
        })
    ));
}

#[test]
fn dedup_partition_key_isolates_tiers_tenants_and_jurisdictions() {
    let cid = raw_content_id(b"identical-bytes");
    let local = BlobDeduplicationTier::LocalSingleUserPlaintext.dedup_partition_key(&cid);
    let public = BlobDeduplicationTier::PublicImmutablePlaintext.dedup_partition_key(&cid);
    let t1_eu = BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id: 1,
        jurisdiction: "eu-west".to_owned(),
    }
    .dedup_partition_key(&cid);
    let t2_eu = BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id: 2,
        jurisdiction: "eu-west".to_owned(),
    }
    .dedup_partition_key(&cid);
    let t1_us = BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id: 1,
        jurisdiction: "us-east".to_owned(),
    }
    .dedup_partition_key(&cid);

    let unique: BTreeSet<[u8; 32]> = [local, public, t1_eu, t2_eu, t1_us].into_iter().collect();
    assert_eq!(unique.len(), 5);
}
