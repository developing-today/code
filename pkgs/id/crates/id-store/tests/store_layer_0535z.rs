//! Integration tests for id-store blob deduplication scope isolation (Refs #21506).

use std::error::Error;

use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, Released, ScopeSecret, SecretTable, StoreKind,
    dedup_key,
};

#[test]
fn local_and_public_scopes_produce_disjoint_deterministic_keys() -> Result<(), Box<dyn Error>> {
    let secrets = SecretTable::default();
    assert!(secrets.is_empty());
    assert_eq!(secrets.len(), 0);

    let digest_a = [0x11u8; 32];
    let digest_b = [0x22u8; 32];

    let local_a1 = dedup_key(&DedupScope::Local, &digest_a, &secrets)?;
    let local_a2 = dedup_key(&DedupScope::Local, &digest_a, &secrets)?;
    let public_a = dedup_key(&DedupScope::Public, &digest_a, &secrets)?;
    let local_b = dedup_key(&DedupScope::Local, &digest_b, &secrets)?;

    assert_eq!(local_a1, local_a2);
    assert_ne!(local_a1, public_a);
    assert_ne!(local_a1, local_b);

    let secret = ScopeSecret::new([0x42u8; 32]);
    assert_eq!(format!("{secret:?}"), "ScopeSecret(..)");
    Ok(())
}

#[test]
fn shared_bucket_rejects_local_scope_admit_and_release() {
    let secrets = SecretTable::default();
    let digest = [0x33u8; 32];
    let mut index = DedupIndex::new(StoreKind::SharedBucket);

    assert_eq!(index.kind(), StoreKind::SharedBucket);
    assert!(index.is_empty());

    let admit_err = index.admit(&DedupScope::Local, &digest, &secrets);
    assert_eq!(admit_err, Err(DedupError::LocalScopeInSharedBucket));

    let release_err = index.release(&DedupScope::Local, &digest, &secrets);
    assert_eq!(release_err, Err(DedupError::LocalScopeInSharedBucket));

    assert_eq!(
        DedupError::LocalScopeInSharedBucket.class(),
        "local_scope_in_shared_bucket"
    );
    assert_eq!(DedupError::UnknownObject.class(), "unknown_object");
    assert!(index.is_empty());
    assert_eq!(index.objects(), 0);
    assert_eq!(index.total_references(), 0);
}

#[test]
fn admit_deduplicate_and_release_lifecycle_tracks_reference_counts() -> Result<(), Box<dyn Error>> {
    let secrets = SecretTable::default();
    let digest = [0x55u8; 32];
    let mut index = DedupIndex::new(StoreKind::LocalSingleUser);

    let first = index.admit(&DedupScope::Local, &digest, &secrets)?;
    assert!(first.is_stored());
    assert!(!first.is_deduplicated());
    let local_key = first.key();
    assert!(index.contains(&local_key));
    assert_eq!(index.references(&local_key), 1);

    let second = index.admit(&DedupScope::Local, &digest, &secrets)?;
    assert!(second.is_deduplicated());
    assert_eq!(second, Admitted::Deduplicated(local_key));
    assert_eq!(index.references(&local_key), 2);

    let public = index.admit(&DedupScope::Public, &digest, &secrets)?;
    assert!(public.is_stored());
    assert_ne!(public.key(), local_key);
    assert_eq!(index.objects(), 2);
    assert_eq!(index.total_references(), 3);

    let first_release = index.release(&DedupScope::Local, &digest, &secrets)?;
    assert_eq!(first_release, Released::StillReferenced { remaining: 1 });
    assert_eq!(index.references(&local_key), 1);

    let last_release = index.release(&DedupScope::Local, &digest, &secrets)?;
    assert_eq!(last_release, Released::LastReference { key: local_key });
    assert!(!index.contains(&local_key));
    assert_eq!(index.references(&local_key), 0);
    assert_eq!(index.objects(), 1);
    assert_eq!(index.total_references(), 1);

    let missing_release = index.release(&DedupScope::Local, &digest, &secrets);
    assert_eq!(missing_release, Err(DedupError::UnknownObject));
    Ok(())
}
