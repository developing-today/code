#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based audit suite for `id_store::dedup_scope`
//! (run `063437`, Refs #4405, #20785).
//!
//! Covers:
//! - Cryptographic domain separation across `Local`, `Public`, distinct tenants, and distinct jurisdictions.
//! - Fail-closed `EmptyJurisdiction`, `MissingScopeSecret`, and `LocalScopeInSharedBucket` rejections.
//! - Cross-scope isolation and exact reference-count lifecycle (`Stored` -> `Deduplicated` ->
//!   `StillReferenced` -> `LastReference` -> `UnknownObject`).
//! - Fail-closed `deletion_eligibility` precedence (`StillReferenced > DeletionDisabled > NotLive > Eligible`)
//!   and post-plan lease fencing against `GenerationAuthority`.

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released,
    ScopeSecret, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn tenant_char(c: char) -> TenantId {
    TenantId::parse(&c.to_string().repeat(32)).unwrap()
}

fn scope_tenant(c: char, jur: &str) -> DedupScope {
    DedupScope::Tenant {
        tenant: tenant_char(c),
        jurisdiction: Jurisdiction(jur.to_owned()),
    }
}

fn make_secrets(sa: [u8; 32], sb: [u8; 32], sa_us: [u8; 32]) -> SecretTable {
    let mut table = SecretTable::default();
    table.insert(
        tenant_char('a'),
        Jurisdiction("eu".to_owned()),
        ScopeSecret::new(sa),
    );
    table.insert(
        tenant_char('b'),
        Jurisdiction("eu".to_owned()),
        ScopeSecret::new(sb),
    );
    table.insert(
        tenant_char('a'),
        Jurisdiction("us".to_owned()),
        ScopeSecret::new(sa_us),
    );
    table
}

fn make_canonical(content: [u8; 32]) -> CanonicalId {
    CanonicalId {
        content_id: content,
        payload_id: [0x5A; 32],
    }
}

proptest! {
    #[test]
    fn prop_dedup_key_domain_separation_and_fail_closed_errors(
        content in any::<[u8; 32]>(),
        secret_bytes in any::<[u8; 32]>(),
    ) {
        // Even with identical secret bytes, tenant + jurisdiction framing must separate keys.
        let secrets = make_secrets(secret_bytes, secret_bytes, secret_bytes);
        let k_local = dedup_key(&DedupScope::Local, &content, &secrets).unwrap();
        let k_public = dedup_key(&DedupScope::Public, &content, &secrets).unwrap();
        let k_a_eu = dedup_key(&scope_tenant('a', "eu"), &content, &secrets).unwrap();
        let k_b_eu = dedup_key(&scope_tenant('b', "eu"), &content, &secrets).unwrap();
        let k_a_us = dedup_key(&scope_tenant('a', "us"), &content, &secrets).unwrap();

        let keys = [k_local, k_public, k_a_eu, k_b_eu, k_a_us];
        for i in 0..keys.len() {
            for j in (i + 1)..keys.len() {
                prop_assert_ne!(keys[i], keys[j]);
            }
        }

        // Empty jurisdiction fails closed.
        let empty_err = dedup_key(&scope_tenant('a', ""), &content, &secrets).unwrap_err();
        prop_assert_eq!(empty_err.clone(), DedupError::EmptyJurisdiction);
        prop_assert_eq!(empty_err.class(), "empty_jurisdiction");

        // Missing secret fails closed (never downgraded).
        let missing_err = dedup_key(&scope_tenant('c', "eu"), &content, &secrets).unwrap_err();
        prop_assert_eq!(missing_err.clone(), DedupError::MissingScopeSecret);
        prop_assert_eq!(missing_err.class(), "missing_scope_secret");
    }

    #[test]
    fn prop_shared_bucket_refuses_local_and_isolates_tenant_refcounts(
        content in any::<[u8; 32]>(),
        sa in any::<[u8; 32]>(),
        sb in any::<[u8; 32]>(),
        n_a in 1u64..=6u64,
        n_b in 1u64..=6u64,
    ) {
        let secrets = make_secrets(sa, sb, sa);
        let mut index = DedupIndex::new(StoreKind::SharedBucket);

        prop_assert_eq!(
            index.admit(&DedupScope::Local, &content, &secrets),
            Err(DedupError::LocalScopeInSharedBucket)
        );
        prop_assert_eq!(
            index.release(&DedupScope::Local, &content, &secrets),
            Err(DedupError::LocalScopeInSharedBucket)
        );

        let scope_a = scope_tenant('a', "eu");
        let scope_b = scope_tenant('b', "eu");

        let mut key_a = None;
        for i in 0..n_a {
            let adm = index.admit(&scope_a, &content, &secrets).unwrap();
            if i == 0 {
                prop_assert!(adm.is_stored());
                key_a = Some(adm.key());
            } else {
                prop_assert!(adm.is_deduplicated());
            }
        }

        let mut key_b = None;
        for i in 0..n_b {
            let adm = index.admit(&scope_b, &content, &secrets).unwrap();
            if i == 0 {
                prop_assert!(adm.is_stored());
                key_b = Some(adm.key());
            } else {
                prop_assert!(adm.is_deduplicated());
            }
        }

        let ka = key_a.unwrap();
        let kb = key_b.unwrap();
        prop_assert_ne!(ka, kb);
        prop_assert_eq!(index.objects(), 2);
        prop_assert_eq!(index.references(&ka), n_a);
        prop_assert_eq!(index.references(&kb), n_b);
        prop_assert_eq!(index.total_references(), n_a + n_b);

        // Public scope holds nothing: releasing Public cannot touch tenant A or B.
        prop_assert_eq!(
            index.release(&DedupScope::Public, &content, &secrets),
            Err(DedupError::UnknownObject)
        );
        prop_assert_eq!(index.references(&ka), n_a);
        prop_assert_eq!(index.references(&kb), n_b);
    }

    #[test]
    fn prop_admit_release_lifecycle_exact_refcount_and_last_reference(
        content in any::<[u8; 32]>(),
        sa in any::<[u8; 32]>(),
        n in 1u64..=10u64,
    ) {
        let secrets = make_secrets(sa, sa, sa);
        let scope = scope_tenant('a', "eu");
        let mut index = DedupIndex::new(StoreKind::SharedBucket);

        let first = index.admit(&scope, &content, &secrets).unwrap();
        let key = match first {
            Admitted::Stored(k) => k,
            Admitted::Deduplicated(_) => return Err(TestCaseError::fail("first admit must store")),
        };
        for _ in 1..n {
            prop_assert_eq!(index.admit(&scope, &content, &secrets).unwrap(), Admitted::Deduplicated(key));
        }
        prop_assert_eq!(index.references(&key), n);
        prop_assert!(index.contains(&key));

        for rem in (1..n).rev() {
            let rel = index.release(&scope, &content, &secrets).unwrap();
            prop_assert_eq!(rel, Released::StillReferenced { remaining: rem });
            prop_assert!(!rel.is_last_reference());
            prop_assert_eq!(rel.remaining(), rem);
        }

        let last = index.release(&scope, &content, &secrets).unwrap();
        prop_assert_eq!(last, Released::LastReference { key });
        prop_assert!(last.is_last_reference());
        prop_assert_eq!(last.remaining(), 0);
        prop_assert!(index.is_empty());
        prop_assert!(!index.contains(&key));

        prop_assert_eq!(
            index.release(&scope, &content, &secrets),
            Err(DedupError::UnknownObject)
        );
    }

    #[test]
    fn prop_deletion_eligibility_precedence_and_post_plan_lease_fence(
        content in any::<[u8; 32]>(),
        sa in any::<[u8; 32]>(),
        lease_ttl in 2u64..=1_000u64,
    ) {
        let secrets = make_secrets(sa, sa, sa);
        let scope = scope_tenant('a', "eu");
        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let key = index.admit(&scope, &content, &secrets).unwrap().key();
        let cid = make_canonical(content);

        // 1. Referenced + unproven + unregistered -> StillReferenced wins.
        let mut auth = GenerationAuthority::new();
        prop_assert_eq!(
            deletion_eligibility(&index, &key, &auth, &cid),
            DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
        );

        // 2. Released + unproven -> DeletionDisabled wins even before registration.
        index.release(&scope, &content, &secrets).unwrap();
        prop_assert_eq!(
            deletion_eligibility(&index, &key, &auth, &cid),
            DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
        );

        // 3. Proven + unregistered -> NotLive wins.
        auth.attest_fence_proven();
        auth.attest_non_reuse_proven();
        prop_assert_eq!(
            deletion_eligibility(&index, &key, &auth, &cid),
            DeletionEligibility::Blocked(DeletionBlock::NotLive)
        );

        // 4. Proven + registered -> Eligible.
        auth.register(cid).unwrap();
        prop_assert_eq!(
            deletion_eligibility(&index, &key, &auth, &cid),
            DeletionEligibility::Eligible
        );

        // 5. Post-plan lease still blocks fence_tombstone until expiry.
        auth.acquire_lease(&cid, [0x11; 32], lease_ttl).unwrap();
        prop_assert!(auth.fence_tombstone(&cid, lease_ttl - 1).is_err());
        prop_assert!(auth.fence_tombstone(&cid, lease_ttl).is_ok());
    }
}
