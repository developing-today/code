//! Pass-5 property-based audit tests for `id_store::dedup_scope`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-31T02:54:43Z, local=2026-12-30T20:54:43-06:00.
//! Refs #21506.

#![forbid(unsafe_code)]

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released, ScopeSecret,
    SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn parse_tenant(ch: char) -> Result<TenantId, TestCaseError> {
    let raw = ch.to_string().repeat(32);
    TenantId::parse(&raw)
        .map_err(|err| TestCaseError::fail(format!("TenantId::parse failed: {err:?}")))
}

proptest! {
    #[test]
    fn prop_scope_secret_debug_never_leaks_secret_bytes(secret_bytes in any::<[u8; 32]>()) {
        let secret = ScopeSecret::new(secret_bytes);
        let rendered = format!("{secret:?}");
        prop_assert_eq!(rendered.as_str(), "ScopeSecret(..)");
    }

    #[test]
    fn prop_cross_scope_key_isolation_and_error_classes(
        content in any::<[u8; 32]>(),
        sec_a in any::<[u8; 32]>(),
        sec_b in any::<[u8; 32]>(),
        jur_a in "[a-z]{2,8}",
        jur_b in "[a-z]{2,8}",
    ) {
        let ta = parse_tenant('a')?;
        let tb = parse_tenant('b')?;
        let ja = Jurisdiction(jur_a.clone());
        let jb = Jurisdiction(jur_b.clone());

        let mut table = SecretTable::default();
        prop_assert!(table.is_empty());
        table.insert(ta.clone(), ja.clone(), ScopeSecret::new(sec_a));
        table.insert(tb.clone(), jb.clone(), ScopeSecret::new(sec_b));
        prop_assert!(table.contains(&ta, &ja));
        prop_assert!(table.contains(&tb, &jb));
        prop_assert_eq!(table.len(), 2);

        let local_key = dedup_key(&DedupScope::Local, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("local key failed: {err}")))?;
        let public_key = dedup_key(&DedupScope::Public, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("public key failed: {err}")))?;
        let tenant_a_key = dedup_key(
            &DedupScope::Tenant {
                tenant: ta.clone(),
                jurisdiction: ja.clone(),
            },
            &content,
            &table,
        )
        .map_err(|err| TestCaseError::fail(format!("tenant a key failed: {err}")))?;
        let tenant_b_key = dedup_key(
            &DedupScope::Tenant {
                tenant: tb.clone(),
                jurisdiction: jb.clone(),
            },
            &content,
            &table,
        )
        .map_err(|err| TestCaseError::fail(format!("tenant b key failed: {err}")))?;

        // All four scopes produce distinct physical keys for the same content.
        prop_assert_ne!(local_key, public_key);
        prop_assert_ne!(local_key, tenant_a_key);
        prop_assert_ne!(public_key, tenant_a_key);
        prop_assert_ne!(tenant_a_key, tenant_b_key);

        // Empty jurisdiction and missing secret fail closed with stable class names.
        let empty_jur = DedupScope::Tenant {
            tenant: ta,
            jurisdiction: Jurisdiction(String::new()),
        };
        let Err(empty_err) = dedup_key(&empty_jur, &content, &table) else {
            return Err(TestCaseError::fail("expected EmptyJurisdiction error"));
        };
        prop_assert_eq!(empty_err.clone(), DedupError::EmptyJurisdiction);
        prop_assert_eq!(empty_err.class(), "empty_jurisdiction");

        let tc = parse_tenant('c')?;
        let missing_scope = DedupScope::Tenant {
            tenant: tc,
            jurisdiction: ja,
        };
        let Err(missing_err) = dedup_key(&missing_scope, &content, &table) else {
            return Err(TestCaseError::fail("expected MissingScopeSecret error"));
        };
        prop_assert_eq!(missing_err.clone(), DedupError::MissingScopeSecret);
        prop_assert_eq!(missing_err.class(), "missing_scope_secret");
    }

    #[test]
    fn prop_admit_release_lifecycle_and_shared_bucket_isolation(
        content in any::<[u8; 32]>(),
        sec_a in any::<[u8; 32]>(),
        sec_b in any::<[u8; 32]>(),
        admit_count in 1usize..=8usize,
    ) {
        let ta = parse_tenant('a')?;
        let tb = parse_tenant('b')?;
        let jur = Jurisdiction("us".to_owned());

        let mut table = SecretTable::default();
        table.insert(ta.clone(), jur.clone(), ScopeSecret::new(sec_a));
        table.insert(tb.clone(), jur.clone(), ScopeSecret::new(sec_b));

        let scope_a = DedupScope::Tenant {
            tenant: ta,
            jurisdiction: jur.clone(),
        };
        let scope_b = DedupScope::Tenant {
            tenant: tb,
            jurisdiction: jur,
        };

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        prop_assert_eq!(index.kind(), StoreKind::SharedBucket);
        prop_assert!(index.is_empty());

        // Shared bucket must refuse DedupScope::Local for both admit and release.
        prop_assert_eq!(
            index.admit(&DedupScope::Local, &content, &table),
            Err(DedupError::LocalScopeInSharedBucket)
        );
        prop_assert_eq!(
            index.release(&DedupScope::Local, &content, &table),
            Err(DedupError::LocalScopeInSharedBucket)
        );

        let first = index
            .admit(&scope_a, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("first admit failed: {err}")))?;
        prop_assert!(first.is_stored());
        prop_assert!(!first.is_deduplicated());
        let key_a = first.key();

        for _ in 1..admit_count {
            let dup = index
                .admit(&scope_a, &content, &table)
                .map_err(|err| TestCaseError::fail(format!("dup admit failed: {err}")))?;
            prop_assert!(dup.is_deduplicated());
            prop_assert_eq!(dup.key(), key_a);
        }

        prop_assert_eq!(index.objects(), 1);
        prop_assert_eq!(index.references(&key_a), admit_count as u64);
        prop_assert_eq!(index.total_references(), admit_count as u64);
        prop_assert!(index.contains(&key_a));

        // Scope B cannot release scope A's object.
        prop_assert_eq!(
            index.release(&scope_b, &content, &table),
            Err(DedupError::UnknownObject)
        );

        // Release all references in scope A; last one frees the key.
        for remaining_expected in (1..admit_count).rev() {
            let rel = index
                .release(&scope_a, &content, &table)
                .map_err(|err| TestCaseError::fail(format!("release failed: {err}")))?;
            prop_assert!(!rel.is_last_reference());
            prop_assert_eq!(rel.remaining(), remaining_expected as u64);
            prop_assert_eq!(
                rel,
                Released::StillReferenced {
                    remaining: remaining_expected as u64
                }
            );
        }

        let final_rel = index
            .release(&scope_a, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("final release failed: {err}")))?;
        prop_assert!(final_rel.is_last_reference());
        prop_assert_eq!(final_rel.remaining(), 0);
        prop_assert_eq!(final_rel, Released::LastReference { key: key_a });
        prop_assert!(index.is_empty());
        prop_assert_eq!(index.total_references(), 0);
        prop_assert_eq!(
            index.release(&scope_a, &content, &table),
            Err(DedupError::UnknownObject)
        );
    }

    #[test]
    fn prop_deletion_eligibility_precedence_is_fail_closed(
        content in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        still_referenced in any::<bool>(),
        fence_proven in any::<bool>(),
        non_reuse_proven in any::<bool>(),
        registered in any::<bool>(),
    ) {
        let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
        let empty_secrets = SecretTable::default();
        let key = dedup_key(&DedupScope::Local, &content, &empty_secrets)
            .map_err(|err| TestCaseError::fail(format!("dedup_key failed: {err}")))?;
        if still_referenced {
            let _ = index
                .admit(&DedupScope::Local, &content, &empty_secrets)
                .map_err(|err| TestCaseError::fail(format!("admit failed: {err}")))?;
        }

        let canonical = CanonicalId {
            content_id: content,
            payload_id,
        };
        let mut authority = GenerationAuthority::new();
        if registered {
            authority
                .register(canonical)
                .map_err(|err| TestCaseError::fail(format!("register failed: {err:?}")))?;
        }
        if fence_proven {
            authority.attest_fence_proven();
        }
        if non_reuse_proven {
            authority.attest_non_reuse_proven();
        }

        let plan = deletion_eligibility(&index, &key, &authority, &canonical);
        if still_referenced {
            prop_assert_eq!(plan, DeletionEligibility::Blocked(DeletionBlock::StillReferenced));
            prop_assert!(plan.is_blocked());
            prop_assert_eq!(plan.block(), Some(DeletionBlock::StillReferenced));
        } else if !(fence_proven && non_reuse_proven) {
            prop_assert_eq!(plan, DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled));
            prop_assert!(plan.is_blocked());
            prop_assert_eq!(plan.block(), Some(DeletionBlock::DeletionDisabled));
        } else if !registered {
            prop_assert_eq!(plan, DeletionEligibility::Blocked(DeletionBlock::NotLive));
            prop_assert!(plan.is_blocked());
            prop_assert_eq!(plan.block(), Some(DeletionBlock::NotLive));
        } else {
            prop_assert_eq!(plan, DeletionEligibility::Eligible);
            prop_assert!(plan.is_eligible());
            prop_assert_eq!(plan.block(), None);
        }
    }
}
