//! Integration tests for `id_store::dedup_scope` (#21506).
//!
//! Covers scope-key domain separation across `Local`, `Public`, tenants, and
//! jurisdictions, `ScopeSecret` debug redaction, `SecretTable` lookup behavior,
//! `DedupIndex` admission/release/isolation semantics, and fail-closed
//! `deletion_eligibility` precedence against `GenerationAuthority`.

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released,
    ScopeSecret, ScopeSecrets, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_tenant(ch: char) -> Result<TenantId, Box<dyn std::error::Error>> {
    let raw: String = std::iter::repeat_n(ch, 32).collect();
    Ok(TenantId::parse(&raw)?)
}

fn make_canonical(content: [u8; 32]) -> CanonicalId {
    CanonicalId {
        content_id: content,
        payload_id: [0x5Au8; 32],
    }
}

#[test]
fn scope_secret_redacts_debug_and_secret_table_tracks_entries() -> TestResult {
    let secret = ScopeSecret::new([0xABu8; 32]);
    assert_eq!(format!("{secret:?}"), "ScopeSecret(..)");

    let mut table = SecretTable::default();
    assert!(table.is_empty());
    assert_eq!(table.len(), 0);

    let t_a = make_tenant('a')?;
    let t_b = make_tenant('b')?;
    let eu = Jurisdiction("eu".to_owned());
    let us = Jurisdiction("us".to_owned());

    table.insert(t_a.clone(), eu.clone(), ScopeSecret::new([1u8; 32]));
    table.insert(t_a.clone(), us.clone(), ScopeSecret::new([2u8; 32]));
    table.insert(t_b.clone(), eu.clone(), ScopeSecret::new([3u8; 32]));

    assert!(!table.is_empty());
    assert_eq!(table.len(), 3);
    assert!(table.contains(&t_a, &eu));
    assert!(table.contains(&t_a, &us));
    assert!(table.contains(&t_b, &eu));
    assert!(!table.contains(&t_b, &us));
    assert_eq!(table.secret(&t_a, &eu), Some(ScopeSecret::new([1u8; 32])));
    assert_eq!(table.secret(&t_b, &us), None);
    Ok(())
}

#[test]
fn dedup_key_separates_all_scopes_and_rejects_empty_or_unkeyed_tenant_scopes() -> TestResult {
    let t_a = make_tenant('a')?;
    let t_b = make_tenant('b')?;
    let eu = Jurisdiction("eu".to_owned());
    let us = Jurisdiction("us".to_owned());

    let mut secrets = SecretTable::default();
    secrets.insert(t_a.clone(), eu.clone(), ScopeSecret::new([7u8; 32]));
    secrets.insert(t_a.clone(), us.clone(), ScopeSecret::new([7u8; 32]));
    secrets.insert(t_b.clone(), eu.clone(), ScopeSecret::new([7u8; 32]));

    let digest = [0x42u8; 32];
    let k_local = dedup_key(&DedupScope::Local, &digest, &secrets)?;
    let k_public = dedup_key(&DedupScope::Public, &digest, &secrets)?;
    let k_a_eu = dedup_key(
        &DedupScope::Tenant {
            tenant: t_a.clone(),
            jurisdiction: eu.clone(),
        },
        &digest,
        &secrets,
    )?;
    let k_a_us = dedup_key(
        &DedupScope::Tenant {
            tenant: t_a.clone(),
            jurisdiction: us.clone(),
        },
        &digest,
        &secrets,
    )?;
    let k_b_eu = dedup_key(
        &DedupScope::Tenant {
            tenant: t_b.clone(),
            jurisdiction: eu,
        },
        &digest,
        &secrets,
    )?;

    // Even with identical raw secret bytes, tenant and jurisdiction domain framing
    // keeps every scope key distinct.
    let keys = [k_local, k_public, k_a_eu, k_a_us, k_b_eu];
    for (i, left) in keys.iter().enumerate() {
        for (j, right) in keys.iter().enumerate() {
            if i != j {
                assert_ne!(left, right);
            }
        }
    }

    let empty_jur = dedup_key(
        &DedupScope::Tenant {
            tenant: t_a,
            jurisdiction: Jurisdiction(String::new()),
        },
        &digest,
        &secrets,
    );
    assert_eq!(empty_jur, Err(DedupError::EmptyJurisdiction));
    assert_eq!(DedupError::EmptyJurisdiction.class(), "empty_jurisdiction");

    let missing_secret = dedup_key(
        &DedupScope::Tenant {
            tenant: t_b,
            jurisdiction: us,
        },
        &digest,
        &secrets,
    );
    assert_eq!(missing_secret, Err(DedupError::MissingScopeSecret));
    assert_eq!(
        DedupError::MissingScopeSecret.class(),
        "missing_scope_secret"
    );
    Ok(())
}

#[test]
fn shared_bucket_refuses_local_scope_and_isolates_admissions_and_releases() -> TestResult {
    let t_a = make_tenant('a')?;
    let t_b = make_tenant('b')?;
    let eu = Jurisdiction("eu".to_owned());

    let mut secrets = SecretTable::default();
    secrets.insert(t_a.clone(), eu.clone(), ScopeSecret::new([11u8; 32]));
    secrets.insert(t_b.clone(), eu.clone(), ScopeSecret::new([22u8; 32]));

    let scope_a = DedupScope::Tenant {
        tenant: t_a,
        jurisdiction: eu.clone(),
    };
    let scope_b = DedupScope::Tenant {
        tenant: t_b,
        jurisdiction: eu,
    };

    let digest = [0x99u8; 32];
    let mut index = DedupIndex::new(StoreKind::SharedBucket);
    assert_eq!(index.kind(), StoreKind::SharedBucket);
    assert!(index.is_empty());
    assert_eq!(index.total_references(), 0);

    assert_eq!(
        index.admit(&DedupScope::Local, &digest, &secrets),
        Err(DedupError::LocalScopeInSharedBucket)
    );
    assert_eq!(
        index.release(&DedupScope::Local, &digest, &secrets),
        Err(DedupError::LocalScopeInSharedBucket)
    );
    assert_eq!(
        DedupError::LocalScopeInSharedBucket.class(),
        "local_scope_in_shared_bucket"
    );

    let first_a = index.admit(&scope_a, &digest, &secrets)?;
    assert!(first_a.is_stored());
    assert!(!first_a.is_deduplicated());
    let dup_a = index.admit(&scope_a, &digest, &secrets)?;
    assert!(dup_a.is_deduplicated());
    assert_eq!(first_a.key(), dup_a.key());

    // Tenant B uploading the exact same content must see Stored (no cross-tenant oracle).
    let first_b = index.admit(&scope_b, &digest, &secrets)?;
    assert!(first_b.is_stored());
    assert_ne!(first_a.key(), first_b.key());

    assert_eq!(index.objects(), 2);
    assert_eq!(index.total_references(), 3);
    assert!(index.contains(&first_a.key()));
    assert_eq!(index.references(&first_a.key()), 2);
    assert_eq!(index.references(&first_b.key()), 1);

    // Public scope cannot release tenant content.
    assert_eq!(
        index.release(&DedupScope::Public, &digest, &secrets),
        Err(DedupError::UnknownObject)
    );
    assert_eq!(DedupError::UnknownObject.class(), "unknown_object");

    let r1 = index.release(&scope_a, &digest, &secrets)?;
    assert_eq!(r1, Released::StillReferenced { remaining: 1 });
    assert!(!r1.is_last_reference());
    assert_eq!(r1.remaining(), 1);

    let r2 = index.release(&scope_a, &digest, &secrets)?;
    assert_eq!(r2, Released::LastReference { key: first_a.key() });
    assert!(r2.is_last_reference());
    assert_eq!(r2.remaining(), 0);
    assert!(!index.contains(&first_a.key()));
    assert_eq!(index.objects(), 1);
    assert_eq!(index.references(&first_b.key()), 1);
    Ok(())
}

#[test]
fn deletion_eligibility_enforces_fail_closed_precedence() -> TestResult {
    let secrets = SecretTable::default();
    let digest = [0xCDu8; 32];
    let canonical = make_canonical(digest);

    let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
    let admitted = index.admit(&DedupScope::Local, &digest, &secrets)?;
    let key = admitted.key();
    assert!(matches!(admitted, Admitted::Stored(_)));

    // 1. Even with a fully proven and live authority, active references block deletion first.
    let mut proven = GenerationAuthority::new();
    proven.register(canonical)?;
    proven.attest_fence_proven();
    proven.attest_non_reuse_proven();

    let blocked_ref = deletion_eligibility(&index, &key, &proven, &canonical);
    assert_eq!(
        blocked_ref,
        DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
    );
    assert!(blocked_ref.is_blocked());
    assert!(!blocked_ref.is_eligible());
    assert_eq!(blocked_ref.block(), Some(DeletionBlock::StillReferenced));
    assert_eq!(DeletionBlock::StillReferenced.class(), "still_referenced");

    // Release the final reference.
    let released = index.release(&DedupScope::Local, &digest, &secrets)?;
    assert_eq!(released, Released::LastReference { key });

    // 2. Unproven authority blocks deletion with DeletionDisabled.
    let mut unproven = GenerationAuthority::new();
    unproven.register(canonical)?;
    let blocked_disabled = deletion_eligibility(&index, &key, &unproven, &canonical);
    assert_eq!(
        blocked_disabled,
        DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
    );
    assert_eq!(DeletionBlock::DeletionDisabled.class(), "deletion_disabled");

    // 3. Proven authority without a live generation blocks with NotLive.
    let other_canonical = make_canonical([0xEEu8; 32]);
    let blocked_not_live = deletion_eligibility(&index, &key, &proven, &other_canonical);
    assert_eq!(
        blocked_not_live,
        DeletionEligibility::Blocked(DeletionBlock::NotLive)
    );
    assert_eq!(DeletionBlock::NotLive.class(), "not_live");

    // 4. Zero references + proven authority + live generation -> Eligible.
    let eligible = deletion_eligibility(&index, &key, &proven, &canonical);
    assert_eq!(eligible, DeletionEligibility::Eligible);
    assert!(eligible.is_eligible());
    assert!(!eligible.is_blocked());
    assert_eq!(eligible.block(), None);
    Ok(())
}
