//! Integration tests for `id_store::dedup_scope` (#21506): multi-tenant
//! deduplication isolation, scope secret redaction, release semantics, and
//! `deletion_eligibility` precedence against `GenerationAuthority`.

use anyhow::{Result, ensure};
use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released,
    ScopeSecret, ScopeSecrets, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};

fn tenant(ch: char) -> Result<TenantId> {
    let raw = ch.to_string().repeat(32);
    TenantId::parse(&raw).map_err(|err| anyhow::anyhow!("tenant parse failed: {err:?}"))
}

fn digest(label: &str) -> [u8; 32] {
    *blake3::hash(label.as_bytes()).as_bytes()
}

fn canonical(content_id: [u8; 32]) -> CanonicalId {
    CanonicalId {
        content_id,
        payload_id: [0x5a; 32],
    }
}

#[test]
fn secret_table_debug_redacts_bytes_and_isolates_tenant_jurisdictions() -> Result<()> {
    let secret_eu = ScopeSecret::new([0x11; 32]);
    let secret_us = ScopeSecret::new([0x22; 32]);
    assert_eq!(format!("{secret_eu:?}"), "ScopeSecret(..)");

    let tenant_a = tenant('a')?;
    let tenant_b = tenant('b')?;
    let eu = Jurisdiction("eu".into());
    let us = Jurisdiction("us".into());

    let mut table = SecretTable::default();
    assert!(table.is_empty());
    assert_eq!(table.len(), 0);

    table.insert(tenant_a.clone(), eu.clone(), secret_eu.clone());
    table.insert(tenant_a.clone(), us.clone(), secret_us.clone());
    table.insert(tenant_b.clone(), eu.clone(), ScopeSecret::new([0x33; 32]));

    assert!(!table.is_empty());
    assert_eq!(table.len(), 3);
    assert!(table.contains(&tenant_a, &eu));
    assert!(table.contains(&tenant_a, &us));
    assert!(!table.contains(&tenant_b, &us));
    assert_eq!(table.secret(&tenant_a, &eu), Some(secret_eu));
    assert_eq!(table.secret(&tenant_a, &us), Some(secret_us));
    assert_eq!(table.secret(&tenant_b, &us), None);

    let payload = digest("shared-plaintext-payload");
    let key_a_eu = dedup_key(
        &DedupScope::Tenant {
            tenant: tenant_a.clone(),
            jurisdiction: eu.clone(),
        },
        &payload,
        &table,
    )?;
    let key_a_us = dedup_key(
        &DedupScope::Tenant {
            tenant: tenant_a.clone(),
            jurisdiction: us,
        },
        &payload,
        &table,
    )?;
    let key_b_eu = dedup_key(
        &DedupScope::Tenant {
            tenant: tenant_b,
            jurisdiction: eu,
        },
        &payload,
        &table,
    )?;
    let key_pub = dedup_key(&DedupScope::Public, &payload, &table)?;
    let key_loc = dedup_key(&DedupScope::Local, &payload, &table)?;

    // Every scope produces a distinct, non-colliding physical dedup key.
    assert_ne!(key_a_eu, key_a_us);
    assert_ne!(key_a_eu, key_b_eu);
    assert_ne!(key_a_eu, key_pub);
    assert_ne!(key_pub, key_loc);

    // Empty jurisdiction and missing secret fail closed with stable error classes.
    let empty_err = dedup_key(
        &DedupScope::Tenant {
            tenant: tenant_a.clone(),
            jurisdiction: Jurisdiction(String::new()),
        },
        &payload,
        &table,
    );
    assert_eq!(empty_err, Err(DedupError::EmptyJurisdiction));
    assert_eq!(DedupError::EmptyJurisdiction.class(), "empty_jurisdiction");

    let missing_err = dedup_key(
        &DedupScope::Tenant {
            tenant: tenant_a,
            jurisdiction: Jurisdiction("jp".into()),
        },
        &payload,
        &table,
    );
    assert_eq!(missing_err, Err(DedupError::MissingScopeSecret));
    assert_eq!(
        DedupError::MissingScopeSecret.class(),
        "missing_scope_secret"
    );
    Ok(())
}

#[test]
fn shared_bucket_rejects_local_scope_and_isolates_admit_and_release() -> Result<()> {
    let tenant_a = tenant('a')?;
    let tenant_b = tenant('b')?;
    let eu = Jurisdiction("eu".into());

    let mut table = SecretTable::default();
    table.insert(tenant_a.clone(), eu.clone(), ScopeSecret::new([0x44; 32]));
    table.insert(tenant_b.clone(), eu.clone(), ScopeSecret::new([0x55; 32]));

    let scope_a = DedupScope::Tenant {
        tenant: tenant_a,
        jurisdiction: eu.clone(),
    };
    let scope_b = DedupScope::Tenant {
        tenant: tenant_b,
        jurisdiction: eu,
    };
    let payload = digest("cross-tenant-isolation");

    let mut shared = DedupIndex::new(StoreKind::SharedBucket);
    assert_eq!(shared.kind(), StoreKind::SharedBucket);
    assert!(shared.is_empty());

    assert_eq!(
        shared.admit(&DedupScope::Local, &payload, &table),
        Err(DedupError::LocalScopeInSharedBucket)
    );
    assert_eq!(
        shared.release(&DedupScope::Local, &payload, &table),
        Err(DedupError::LocalScopeInSharedBucket)
    );
    assert_eq!(
        DedupError::LocalScopeInSharedBucket.class(),
        "local_scope_in_shared_bucket"
    );

    let first_a = shared.admit(&scope_a, &payload, &table)?;
    assert!(first_a.is_stored());
    assert!(!first_a.is_deduplicated());

    let second_a = shared.admit(&scope_a, &payload, &table)?;
    assert!(second_a.is_deduplicated());
    assert_eq!(first_a.key(), second_a.key());

    // Tenant B admitting identical bytes creates a brand-new physical object.
    let first_b = shared.admit(&scope_b, &payload, &table)?;
    assert_eq!(first_b, Admitted::Stored(first_b.key()));
    assert_ne!(first_a.key(), first_b.key());
    assert_eq!(shared.objects(), 2);
    assert_eq!(shared.total_references(), 3);

    // Public scope cannot release tenant A or B's object.
    assert_eq!(
        shared.release(&DedupScope::Public, &payload, &table),
        Err(DedupError::UnknownObject)
    );
    assert_eq!(DedupError::UnknownObject.class(), "unknown_object");

    // Releasing tenant B's single reference leaves tenant A's two references intact.
    let rel_b = shared.release(&scope_b, &payload, &table)?;
    assert_eq!(rel_b, Released::LastReference { key: first_b.key() });
    assert!(rel_b.is_last_reference());
    assert_eq!(rel_b.remaining(), 0);
    assert!(!shared.contains(&first_b.key()));
    assert_eq!(shared.references(&first_a.key()), 2);

    let rel_a1 = shared.release(&scope_a, &payload, &table)?;
    assert_eq!(rel_a1, Released::StillReferenced { remaining: 1 });
    assert!(!rel_a1.is_last_reference());
    assert_eq!(rel_a1.remaining(), 1);

    let rel_a2 = shared.release(&scope_a, &payload, &table)?;
    assert_eq!(rel_a2, Released::LastReference { key: first_a.key() });
    assert!(shared.is_empty());
    assert_eq!(shared.total_references(), 0);
    Ok(())
}

#[test]
fn deletion_eligibility_enforces_precedence_and_authority_fence_leases() -> Result<()> {
    let tenant_a = tenant('a')?;
    let eu = Jurisdiction("eu".into());
    let mut table = SecretTable::default();
    table.insert(tenant_a.clone(), eu.clone(), ScopeSecret::new([0x77; 32]));
    let scope_a = DedupScope::Tenant {
        tenant: tenant_a,
        jurisdiction: eu,
    };
    let payload = digest("deletion-eligibility-precedence");
    let cid = canonical(payload);

    let mut index = DedupIndex::new(StoreKind::SharedBucket);
    let admitted = index.admit(&scope_a, &payload, &table)?;

    // Precedence 1: StillReferenced wins even when authority has deletion disabled.
    let unproven = GenerationAuthority::new();
    let blocked_ref = deletion_eligibility(&index, &admitted.key(), &unproven, &cid);
    assert_eq!(
        blocked_ref,
        DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
    );
    assert!(blocked_ref.is_blocked());
    assert_eq!(blocked_ref.block(), Some(DeletionBlock::StillReferenced));
    assert_eq!(DeletionBlock::StillReferenced.class(), "still_referenced");

    // Release final reference -> Precedence 2: DeletionDisabled wins over NotLive.
    let _ = index.release(&scope_a, &payload, &table)?;
    let blocked_disabled = deletion_eligibility(&index, &admitted.key(), &unproven, &cid);
    assert_eq!(
        blocked_disabled,
        DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
    );
    assert_eq!(DeletionBlock::DeletionDisabled.class(), "deletion_disabled");

    // Proven authority without registered content -> Precedence 3: NotLive.
    let mut authority = GenerationAuthority::new();
    authority.attest_fence_proven();
    authority.attest_non_reuse_proven();
    let blocked_not_live = deletion_eligibility(&index, &admitted.key(), &authority, &cid);
    assert_eq!(
        blocked_not_live,
        DeletionEligibility::Blocked(DeletionBlock::NotLive)
    );
    assert_eq!(DeletionBlock::NotLive.class(), "not_live");

    // Register canonical content -> Eligible.
    authority
        .register(cid)
        .map_err(|err| anyhow::anyhow!("register failed: {err:?}"))?;
    let eligible = deletion_eligibility(&index, &admitted.key(), &authority, &cid);
    assert_eq!(eligible, DeletionEligibility::Eligible);
    assert!(eligible.is_eligible());
    assert_eq!(eligible.block(), None);

    // An upload-intent lease acquired after planning still blocks fence_tombstone until expiry.
    authority
        .acquire_lease(&cid, [0x99; 32], 500)
        .map_err(|err| anyhow::anyhow!("acquire_lease failed: {err:?}"))?;
    ensure!(
        authority.fence_tombstone(&cid, 499).is_err(),
        "active lease must block fence_tombstone before expiry"
    );
    ensure!(
        authority.fence_tombstone(&cid, 500).is_ok(),
        "expired lease must permit fence_tombstone"
    );
    Ok(())
}
