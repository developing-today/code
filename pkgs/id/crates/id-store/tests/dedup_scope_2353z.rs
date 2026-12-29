//! Regression tests for `id_store::dedup_scope` covering shared-bucket
//! local-scope refusal, cross-tenant and cross-jurisdiction key isolation,
//! reference counting and release isolation, and `deletion_eligibility`
//! fail-closed gates (Refs #21506).

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released,
    ScopeSecret, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};

fn make_tenant(ch: char) -> Result<TenantId, Box<dyn std::error::Error>> {
    let raw: String = std::iter::repeat_n(ch, 32).collect();
    Ok(TenantId::parse(&raw)?)
}

fn digest(label: &str) -> [u8; 32] {
    *blake3::hash(label.as_bytes()).as_bytes()
}

#[test]
fn shared_bucket_refuses_local_empty_jurisdiction_and_missing_secret()
-> Result<(), Box<dyn std::error::Error>> {
    let mut index = DedupIndex::new(StoreKind::SharedBucket);
    let table = SecretTable::default();
    let blob = digest("shared-bucket-guard");

    let local_err = index.admit(&DedupScope::Local, &blob, &table);
    assert_eq!(local_err, Err(DedupError::LocalScopeInSharedBucket));
    assert_eq!(
        DedupError::LocalScopeInSharedBucket.class(),
        "local_scope_in_shared_bucket"
    );
    assert_eq!(
        index.release(&DedupScope::Local, &blob, &table),
        Err(DedupError::LocalScopeInSharedBucket)
    );

    let tenant_a = make_tenant('a')?;
    let empty_juris = DedupScope::Tenant {
        tenant: tenant_a.clone(),
        jurisdiction: Jurisdiction(String::new()),
    };
    assert_eq!(
        index.admit(&empty_juris, &blob, &table),
        Err(DedupError::EmptyJurisdiction)
    );
    assert_eq!(DedupError::EmptyJurisdiction.class(), "empty_jurisdiction");

    let missing_secret = DedupScope::Tenant {
        tenant: tenant_a,
        jurisdiction: Jurisdiction("us".to_owned()),
    };
    assert_eq!(
        index.admit(&missing_secret, &blob, &table),
        Err(DedupError::MissingScopeSecret)
    );
    assert_eq!(
        DedupError::MissingScopeSecret.class(),
        "missing_scope_secret"
    );
    assert!(index.is_empty());
    Ok(())
}

#[test]
fn tenant_jurisdiction_and_public_scopes_isolate_keys_and_releases()
-> Result<(), Box<dyn std::error::Error>> {
    let tenant_a = make_tenant('a')?;
    let tenant_b = make_tenant('b')?;
    let eu = Jurisdiction("eu".to_owned());
    let us = Jurisdiction("us".to_owned());

    let mut table = SecretTable::default();
    // Even with identical secret bytes, tenant/jurisdiction domain separation isolates keys.
    table.insert(tenant_a.clone(), eu.clone(), ScopeSecret::new([42; 32]));
    table.insert(tenant_a.clone(), us.clone(), ScopeSecret::new([42; 32]));
    table.insert(tenant_b.clone(), eu.clone(), ScopeSecret::new([42; 32]));

    let scope_a_eu = DedupScope::Tenant {
        tenant: tenant_a.clone(),
        jurisdiction: eu.clone(),
    };
    let scope_a_us = DedupScope::Tenant {
        tenant: tenant_a,
        jurisdiction: us,
    };
    let scope_b_eu = DedupScope::Tenant {
        tenant: tenant_b,
        jurisdiction: eu,
    };

    let blob = digest("same-plaintext-different-scopes");
    let k_a_eu = dedup_key(&scope_a_eu, &blob, &table)?;
    let k_a_us = dedup_key(&scope_a_us, &blob, &table)?;
    let k_b_eu = dedup_key(&scope_b_eu, &blob, &table)?;
    let k_pub = dedup_key(&DedupScope::Public, &blob, &table)?;
    let k_loc = dedup_key(&DedupScope::Local, &blob, &table)?;

    assert_ne!(k_a_eu, k_a_us);
    assert_ne!(k_a_eu, k_b_eu);
    assert_ne!(k_a_eu, k_pub);
    assert_ne!(k_pub, k_loc);

    let mut index = DedupIndex::new(StoreKind::SharedBucket);
    assert_eq!(
        index.admit(&scope_a_eu, &blob, &table)?,
        Admitted::Stored(k_a_eu)
    );
    assert_eq!(
        index.admit(&scope_b_eu, &blob, &table)?,
        Admitted::Stored(k_b_eu)
    );
    assert_eq!(
        index.admit(&DedupScope::Public, &blob, &table)?,
        Admitted::Stored(k_pub)
    );
    assert_eq!(index.objects(), 3);
    assert_eq!(index.total_references(), 3);

    // Releasing in an unpopulated scope fails without touching other scopes.
    assert_eq!(
        index.release(&scope_a_us, &blob, &table),
        Err(DedupError::UnknownObject)
    );
    assert_eq!(DedupError::UnknownObject.class(), "unknown_object");
    assert_eq!(index.references(&k_a_eu), 1);

    // Releasing tenant A leaves tenant B and Public intact.
    assert_eq!(
        index.release(&scope_a_eu, &blob, &table)?,
        Released::LastReference { key: k_a_eu }
    );
    assert_eq!(index.references(&k_a_eu), 0);
    assert_eq!(index.references(&k_b_eu), 1);
    assert_eq!(index.references(&k_pub), 1);
    Ok(())
}

#[test]
fn deletion_eligibility_enforces_ordered_fail_closed_gates()
-> Result<(), Box<dyn std::error::Error>> {
    let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
    let table = SecretTable::default();
    let blob = digest("gc-candidate");
    let canonical = CanonicalId {
        content_id: blob,
        payload_id: [11; 32],
    };

    let admitted = index.admit(&DedupScope::Local, &blob, &table)?;
    let key = admitted.key();

    // Gate 1: still referenced takes precedence even when authority is unproven.
    let mut authority = GenerationAuthority::new();
    assert_eq!(
        deletion_eligibility(&index, &key, &authority, &canonical),
        DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
    );
    assert_eq!(DeletionBlock::StillReferenced.class(), "still_referenced");

    let released = index.release(&DedupScope::Local, &blob, &table)?;
    assert_eq!(released, Released::LastReference { key });

    // Gate 2: unproven authority blocks with DeletionDisabled.
    assert_eq!(
        deletion_eligibility(&index, &key, &authority, &canonical),
        DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
    );
    assert_eq!(DeletionBlock::DeletionDisabled.class(), "deletion_disabled");

    authority.attest_fence_proven();
    authority.attest_non_reuse_proven();

    // Gate 3: unregistered canonical ID blocks with NotLive.
    assert_eq!(
        deletion_eligibility(&index, &key, &authority, &canonical),
        DeletionEligibility::Blocked(DeletionBlock::NotLive)
    );
    assert_eq!(DeletionBlock::NotLive.class(), "not_live");

    // Once registered and live, eligibility succeeds.
    authority.register(canonical)?;
    assert_eq!(
        deletion_eligibility(&index, &key, &authority, &canonical),
        DeletionEligibility::Eligible
    );
    Ok(())
}
