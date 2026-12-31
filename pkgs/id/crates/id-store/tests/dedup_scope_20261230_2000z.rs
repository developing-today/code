//! Integration tests for `id_store::dedup_scope` (Refs #21506).
//!
//! Verifies `SecretTable` inspection and debug redaction, `dedup_key` isolation
//! across local/public/tenant/jurisdiction scopes, `SharedBucket` vs
//! `LocalSingleUser` admission, reference counting, and scope-isolated release.

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, Released, ScopeSecret, SecretTable, StoreKind,
    dedup_key,
};

fn parse_tenant(ch: char) -> Option<TenantId> {
    TenantId::parse(&ch.to_string().repeat(32)).ok()
}

#[test]
fn secret_table_inspection_and_secret_debug_redaction() {
    let secret = ScopeSecret::new([0x5a_u8; 32]);
    let debug_str = format!("{secret:?}");
    assert_eq!(debug_str, "ScopeSecret(..)");
    assert!(!debug_str.contains("90"));

    let (Some(ta), Some(tb)) = (parse_tenant('a'), parse_tenant('b')) else {
        assert!(false, "valid 32-char tenant IDs must parse");
        return;
    };
    let eu = Jurisdiction("eu".into());
    let us = Jurisdiction("us".into());

    let mut table = SecretTable::default();
    assert!(table.is_empty());
    assert_eq!(table.len(), 0);
    assert!(!table.contains(&ta, &eu));

    table.insert(ta.clone(), eu.clone(), ScopeSecret::new([1_u8; 32]));
    table.insert(ta.clone(), us.clone(), ScopeSecret::new([2_u8; 32]));
    table.insert(tb.clone(), eu.clone(), ScopeSecret::new([3_u8; 32]));

    assert!(!table.is_empty());
    assert_eq!(table.len(), 3);
    assert!(table.contains(&ta, &eu));
    assert!(table.contains(&ta, &us));
    assert!(table.contains(&tb, &eu));
    assert!(!table.contains(&tb, &us));
}

#[test]
fn dedup_key_isolates_scopes_tenants_and_jurisdictions_and_validates_inputs() {
    let (Some(ta), Some(tb)) = (parse_tenant('a'), parse_tenant('b')) else {
        assert!(false, "valid tenant IDs must parse");
        return;
    };
    let eu = Jurisdiction("eu".into());
    let us = Jurisdiction("us".into());
    let empty_jur = Jurisdiction(String::new());

    let mut secrets = SecretTable::default();
    // Even with identical raw secret bytes, distinct (tenant, jurisdiction) pairs yield distinct keys.
    secrets.insert(ta.clone(), eu.clone(), ScopeSecret::new([7_u8; 32]));
    secrets.insert(ta.clone(), us.clone(), ScopeSecret::new([7_u8; 32]));
    secrets.insert(tb.clone(), eu.clone(), ScopeSecret::new([7_u8; 32]));

    let content = [0x42_u8; 32];

    let k_local = dedup_key(&DedupScope::Local, &content, &secrets);
    let k_public = dedup_key(&DedupScope::Public, &content, &secrets);
    let k_ta_eu = dedup_key(
        &DedupScope::Tenant {
            tenant: ta.clone(),
            jurisdiction: eu.clone(),
        },
        &content,
        &secrets,
    );
    let k_ta_us = dedup_key(
        &DedupScope::Tenant {
            tenant: ta.clone(),
            jurisdiction: us.clone(),
        },
        &content,
        &secrets,
    );
    let k_tb_eu = dedup_key(
        &DedupScope::Tenant {
            tenant: tb.clone(),
            jurisdiction: eu,
        },
        &content,
        &secrets,
    );

    match (k_local, k_public, k_ta_eu, k_ta_us, k_tb_eu) {
        (Ok(kl), Ok(kp), Ok(kae), Ok(kau), Ok(kbe)) => {
            assert_ne!(kl, kp);
            assert_ne!(kl, kae);
            assert_ne!(kp, kae);
            assert_ne!(kae, kau);
            assert_ne!(kae, kbe);
            assert_ne!(kau, kbe);
        }
        other => assert!(
            false,
            "expected all valid dedup_key calls to succeed: {other:?}"
        ),
    }

    // Empty jurisdiction and missing secret fail closed with stable error classes.
    let err_empty = dedup_key(
        &DedupScope::Tenant {
            tenant: ta,
            jurisdiction: empty_jur,
        },
        &content,
        &secrets,
    );
    assert_eq!(err_empty, Err(DedupError::EmptyJurisdiction));
    assert_eq!(DedupError::EmptyJurisdiction.class(), "empty_jurisdiction");

    let err_missing = dedup_key(
        &DedupScope::Tenant {
            tenant: tb,
            jurisdiction: us,
        },
        &content,
        &secrets,
    );
    assert_eq!(err_missing, Err(DedupError::MissingScopeSecret));
    assert_eq!(
        DedupError::MissingScopeSecret.class(),
        "missing_scope_secret"
    );
    assert_eq!(
        DedupError::LocalScopeInSharedBucket.class(),
        "local_scope_in_shared_bucket"
    );
    assert_eq!(DedupError::UnknownObject.class(), "unknown_object");
}

#[test]
fn shared_bucket_refuses_local_scope_and_isolates_tenant_admit_and_release() {
    let (Some(ta), Some(tb)) = (parse_tenant('a'), parse_tenant('b')) else {
        assert!(false, "valid tenant IDs must parse");
        return;
    };
    let eu = Jurisdiction("eu".into());

    let mut secrets = SecretTable::default();
    secrets.insert(ta.clone(), eu.clone(), ScopeSecret::new([11_u8; 32]));
    secrets.insert(tb.clone(), eu.clone(), ScopeSecret::new([22_u8; 32]));

    let scope_a = DedupScope::Tenant {
        tenant: ta,
        jurisdiction: eu.clone(),
    };
    let scope_b = DedupScope::Tenant {
        tenant: tb,
        jurisdiction: eu,
    };
    let content = [0x99_u8; 32];

    let mut index = DedupIndex::new(StoreKind::SharedBucket);
    assert_eq!(index.kind(), StoreKind::SharedBucket);
    assert!(index.is_empty());
    assert_eq!(index.objects(), 0);
    assert_eq!(index.total_references(), 0);

    // Local scope is refused in a shared bucket for both admit and release.
    assert_eq!(
        index.admit(&DedupScope::Local, &content, &secrets),
        Err(DedupError::LocalScopeInSharedBucket)
    );
    assert_eq!(
        index.release(&DedupScope::Local, &content, &secrets),
        Err(DedupError::LocalScopeInSharedBucket)
    );

    // Tenant A stores content once, then deduplicates on second upload.
    let key_a = match index.admit(&scope_a, &content, &secrets) {
        Ok(admitted) => {
            assert!(admitted.is_stored());
            assert!(!admitted.is_deduplicated());
            admitted.key()
        }
        Err(err) => {
            assert!(false, "first tenant A admit failed: {err}");
            return;
        }
    };
    match index.admit(&scope_a, &content, &secrets) {
        Ok(admitted) => {
            assert!(admitted.is_deduplicated());
            assert!(!admitted.is_stored());
            assert_eq!(admitted, Admitted::Deduplicated(key_a));
        }
        Err(err) => assert!(false, "second tenant A admit failed: {err}"),
    }
    assert_eq!(index.references(&key_a), 2);
    assert!(index.contains(&key_a));
    assert_eq!(index.objects(), 1);
    assert_eq!(index.total_references(), 2);

    // Tenant B cannot release Tenant A's object; admitting same content stores a distinct object.
    assert_eq!(
        index.release(&scope_b, &content, &secrets),
        Err(DedupError::UnknownObject)
    );
    let key_b = match index.admit(&scope_b, &content, &secrets) {
        Ok(admitted) => {
            assert!(admitted.is_stored());
            admitted.key()
        }
        Err(err) => {
            assert!(false, "tenant B admit failed: {err}");
            return;
        }
    };
    assert_ne!(key_a, key_b);
    assert_eq!(index.objects(), 2);
    assert_eq!(index.total_references(), 3);

    // Releasing Tenant A twice drops its reference count to 0 and removes only key_a.
    assert_eq!(
        index.release(&scope_a, &content, &secrets),
        Ok(Released::StillReferenced { remaining: 1 })
    );
    assert_eq!(
        index.release(&scope_a, &content, &secrets),
        Ok(Released::LastReference { key: key_a })
    );
    assert!(!index.contains(&key_a));
    assert_eq!(index.references(&key_a), 0);
    assert!(index.contains(&key_b));
    assert_eq!(index.references(&key_b), 1);
    assert_eq!(index.objects(), 1);
    assert_eq!(index.total_references(), 1);
}

#[test]
fn local_single_user_store_permits_local_and_public_scopes_independently() {
    let secrets = SecretTable::default();
    let content = [0x12_u8; 32];
    let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
    assert_eq!(index.kind(), StoreKind::LocalSingleUser);

    let local_admit = index.admit(&DedupScope::Local, &content, &secrets);
    let public_admit = index.admit(&DedupScope::Public, &content, &secrets);
    match (local_admit, public_admit) {
        (Ok(Admitted::Stored(kl)), Ok(Admitted::Stored(kp))) => {
            assert_ne!(kl, kp);
            assert_eq!(index.objects(), 2);
            assert_eq!(index.total_references(), 2);
        }
        other => assert!(false, "expected distinct Stored entries, got {other:?}"),
    }
}
