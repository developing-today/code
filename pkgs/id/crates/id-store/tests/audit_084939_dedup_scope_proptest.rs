#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based audit tests for `id_store::dedup_scope` (run 084939).
//!
//! Covers cross-scope key isolation (Local/Public/Tenant), fail-closed tenant
//! secret and jurisdiction validation, SharedBucket refusal of Local scope,
//! reference-count admit/release lifecycles, cross-scope release isolation,
//! `ScopeSecret` debug redaction, and `deletion_eligibility` ordering.
//!
//! Refs #21506, #20785.

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released, ScopeSecret,
    SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn tenant_from_hex_char(c: char) -> TenantId {
    TenantId::parse(&c.to_string().repeat(32)).unwrap()
}

proptest! {
    #[test]
    fn prop_cross_scope_key_isolation_and_secret_redaction(
        content in any::<[u8; 32]>(),
        sec_a in any::<[u8; 32]>(),
        sec_b in any::<[u8; 32]>(),
        jur_a in "[a-z]{2,8}",
        jur_b in "[a-z]{2,8}",
    ) {
        let ta = tenant_from_hex_char('a');
        let tb = tenant_from_hex_char('b');
        let ja = Jurisdiction(jur_a.clone());
        let jb = Jurisdiction(jur_b.clone());

        let mut secrets = SecretTable::default();
        prop_assert!(secrets.is_empty());
        let secret_a = ScopeSecret::new(sec_a);
        prop_assert_eq!(format!("{secret_a:?}"), "ScopeSecret(..)");

        secrets.insert(ta.clone(), ja.clone(), secret_a);
        secrets.insert(tb.clone(), ja.clone(), ScopeSecret::new(sec_b));
        prop_assert!(secrets.contains(&ta, &ja));
        prop_assert_eq!(secrets.len(), 2);

        let k_local = dedup_key(&DedupScope::Local, &content, &secrets).unwrap();
        let k_public = dedup_key(&DedupScope::Public, &content, &secrets).unwrap();
        let k_ta = dedup_key(
            &DedupScope::Tenant {
                tenant: ta.clone(),
                jurisdiction: ja.clone(),
            },
            &content,
            &secrets,
        )
        .unwrap();
        let k_tb = dedup_key(
            &DedupScope::Tenant {
                tenant: tb,
                jurisdiction: ja,
            },
            &content,
            &secrets,
        )
        .unwrap();

        prop_assert_ne!(k_local, k_public);
        prop_assert_ne!(k_local, k_ta);
        prop_assert_ne!(k_public, k_ta);
        prop_assert_ne!(k_ta, k_tb);

        // Empty jurisdiction and missing secret fail closed.
        let err_empty = dedup_key(
            &DedupScope::Tenant {
                tenant: ta.clone(),
                jurisdiction: Jurisdiction(String::new()),
            },
            &content,
            &secrets,
        )
        .unwrap_err();
        prop_assert_eq!(err_empty.clone(), DedupError::EmptyJurisdiction);
        prop_assert_eq!(err_empty.class(), "empty_jurisdiction");

        if jur_b != jur_a {
            let err_missing = dedup_key(
                &DedupScope::Tenant {
                    tenant: ta,
                    jurisdiction: jb,
                },
                &content,
                &secrets,
            )
            .unwrap_err();
            prop_assert_eq!(err_missing.clone(), DedupError::MissingScopeSecret);
            prop_assert_eq!(err_missing.class(), "missing_scope_secret");
        }
    }

    #[test]
    fn prop_shared_bucket_rejects_local_scope_on_admit_and_release(
        content in any::<[u8; 32]>(),
    ) {
        let secrets = SecretTable::default();
        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        prop_assert_eq!(index.kind(), StoreKind::SharedBucket);
        prop_assert!(index.is_empty());

        let admit_err = index.admit(&DedupScope::Local, &content, &secrets).unwrap_err();
        prop_assert_eq!(admit_err.clone(), DedupError::LocalScopeInSharedBucket);
        prop_assert_eq!(admit_err.class(), "local_scope_in_shared_bucket");

        let rel_err = index.release(&DedupScope::Local, &content, &secrets).unwrap_err();
        prop_assert_eq!(rel_err, DedupError::LocalScopeInSharedBucket);
        prop_assert!(index.is_empty());
    }

    #[test]
    fn prop_admit_release_refcount_and_cross_scope_isolation(
        content in any::<[u8; 32]>(),
        admit_count in 1usize..12,
        sec_a in any::<[u8; 32]>(),
        sec_b in any::<[u8; 32]>(),
    ) {
        let ta = tenant_from_hex_char('a');
        let tb = tenant_from_hex_char('b');
        let eu = Jurisdiction("eu".to_owned());

        let mut secrets = SecretTable::default();
        secrets.insert(ta.clone(), eu.clone(), ScopeSecret::new(sec_a));
        secrets.insert(tb.clone(), eu.clone(), ScopeSecret::new(sec_b));

        let scope_a = DedupScope::Tenant {
            tenant: ta,
            jurisdiction: eu.clone(),
        };
        let scope_b = DedupScope::Tenant {
            tenant: tb,
            jurisdiction: eu,
        };

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let first = index.admit(&scope_a, &content, &secrets).unwrap();
        prop_assert!(first.is_stored());
        prop_assert!(!first.is_deduplicated());
        let key_a = first.key();

        for _ in 1..admit_count {
            let next = index.admit(&scope_a, &content, &secrets).unwrap();
            prop_assert!(next.is_deduplicated());
            prop_assert_eq!(next.key(), key_a);
        }

        prop_assert_eq!(index.objects(), 1);
        prop_assert_eq!(index.references(&key_a), u64::try_from(admit_count).unwrap());
        prop_assert_eq!(index.total_references(), u64::try_from(admit_count).unwrap());
        prop_assert!(index.contains(&key_a));

        // Releasing from another tenant or Public scope cannot touch tenant A's refs.
        for other in [&scope_b, &DedupScope::Public] {
            let err = index.release(other, &content, &secrets).unwrap_err();
            prop_assert_eq!(err.clone(), DedupError::UnknownObject);
            prop_assert_eq!(err.class(), "unknown_object");
        }
        prop_assert_eq!(index.references(&key_a), u64::try_from(admit_count).unwrap());

        // Release all references one by one.
        for step in (0..admit_count).rev() {
            let rel = index.release(&scope_a, &content, &secrets).unwrap();
            if step > 0 {
                prop_assert!(!rel.is_last_reference());
                prop_assert_eq!(rel.remaining(), u64::try_from(step).unwrap());
                prop_assert_eq!(
                    rel,
                    Released::StillReferenced {
                        remaining: u64::try_from(step).unwrap()
                    }
                );
            } else {
                prop_assert!(rel.is_last_reference());
                prop_assert_eq!(rel.remaining(), 0);
                prop_assert_eq!(rel, Released::LastReference { key: key_a });
            }
        }
        prop_assert!(index.is_empty());
        prop_assert_eq!(index.total_references(), 0);
    }

    #[test]
    fn prop_deletion_eligibility_precedence(
        content in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
    ) {
        let secrets = SecretTable::default();
        let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
        let admitted = index.admit(&DedupScope::Local, &content, &secrets).unwrap();
        let key = admitted.key();
        let canonical = CanonicalId {
            content_id: content,
            payload_id,
        };

        // 1. Referenced object is blocked even before authority checks.
        let mut authority = GenerationAuthority::new();
        let e1 = deletion_eligibility(&index, &key, &authority, &canonical);
        prop_assert!(e1.is_blocked());
        prop_assert_eq!(e1.block(), Some(DeletionBlock::StillReferenced));
        prop_assert_eq!(DeletionBlock::StillReferenced.class(), "still_referenced");

        // 2. Released, but authority has deletion disabled.
        let rel = index.release(&DedupScope::Local, &content, &secrets).unwrap();
        prop_assert!(rel.is_last_reference());
        let e2 = deletion_eligibility(&index, &key, &authority, &canonical);
        prop_assert_eq!(e2, DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled));
        prop_assert_eq!(DeletionBlock::DeletionDisabled.class(), "deletion_disabled");

        // 3. Deletion enabled, but canonical is not registered (NotLive).
        authority.attest_fence_proven();
        authority.attest_non_reuse_proven();
        let e3 = deletion_eligibility(&index, &key, &authority, &canonical);
        prop_assert_eq!(e3, DeletionEligibility::Blocked(DeletionBlock::NotLive));
        prop_assert_eq!(DeletionBlock::NotLive.class(), "not_live");

        // 4. Canonical registered and live -> Eligible.
        authority.register(canonical).unwrap();
        let e4 = deletion_eligibility(&index, &key, &authority, &canonical);
        prop_assert!(e4.is_eligible());
        prop_assert_eq!(e4.block(), None);
    }
}
