//! Pass-4 property-based audit tests for `id_store::dedup_scope`.
//!
//! Covers:
//! - Scope key separation: `Local`, `Public`, and distinct `(tenant, jurisdiction)`
//!   scopes produce distinct `DedupKey` values for identical content digests, and
//!   `ScopeSecret::fmt` never leaks secret bytes in `Debug` output.
//! - `SharedBucket` rejects `DedupScope::Local` on both `admit` and `release`,
//!   while empty jurisdictions and missing secrets fail closed without mutating
//!   the index.
//! - Reference-count conservation and cross-scope release isolation: admitting
//!   under scope A never allows scope B to release A's object, and `total_references`
//!   equals the exact sum of live admits minus releases.
//! - `deletion_eligibility` strict fail-closed precedence:
//!   `StillReferenced > DeletionDisabled > NotLive > Eligible`.
//!
//! Refs #21506.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released, ScopeSecret,
    SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn make_tenant(ch: char) -> TenantId {
    TenantId::parse(&ch.to_string().repeat(32)).unwrap()
}

fn arb_jurisdiction() -> impl Strategy<Value = Jurisdiction> {
    prop_oneof![
        Just(Jurisdiction("eu".to_string())),
        Just(Jurisdiction("us".to_string())),
        Just(Jurisdiction("jp".to_string())),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn scope_secret_debug_redacts_bytes_and_distinct_scopes_yield_distinct_keys(
        content in any::<[u8; 32]>(),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
    ) {
        let sa = ScopeSecret::new(secret_a);
        prop_assert_eq!(format!("{sa:?}"), "ScopeSecret(..)");

        let eu = Jurisdiction("eu".to_string());
        let us = Jurisdiction("us".to_string());
        let ta = make_tenant('a');
        let tb = make_tenant('b');

        let mut table = SecretTable::default();
        prop_assert!(table.is_empty());
        table.insert(ta.clone(), eu.clone(), sa);
        table.insert(ta.clone(), us.clone(), ScopeSecret::new(secret_a));
        table.insert(tb.clone(), eu.clone(), ScopeSecret::new(secret_b));
        prop_assert_eq!(table.len(), 3);
        prop_assert!(table.contains(&ta, &eu));
        prop_assert!(!table.contains(&tb, &us));

        let k_local = dedup_key(&DedupScope::Local, &content, &table).unwrap();
        let k_public = dedup_key(&DedupScope::Public, &content, &table).unwrap();
        let k_ta_eu = dedup_key(
            &DedupScope::Tenant {
                tenant: ta.clone(),
                jurisdiction: eu.clone(),
            },
            &content,
            &table,
        )
        .unwrap();
        let k_ta_us = dedup_key(
            &DedupScope::Tenant {
                tenant: ta,
                jurisdiction: us,
            },
            &content,
            &table,
        )
        .unwrap();
        let k_tb_eu = dedup_key(
            &DedupScope::Tenant {
                tenant: tb.clone(),
                jurisdiction: eu,
            },
            &content,
            &table,
        )
        .unwrap();

        let keys = [k_local, k_public, k_ta_eu, k_ta_us, k_tb_eu];
        for i in 0..keys.len() {
            for j in (i + 1)..keys.len() {
                prop_assert_ne!(keys[i], keys[j]);
            }
        }

        // Empty jurisdiction and missing secret must fail closed.
        prop_assert_eq!(
            dedup_key(
                &DedupScope::Tenant {
                    tenant: tb.clone(),
                    jurisdiction: Jurisdiction(String::new()),
                },
                &content,
                &table,
            ),
            Err(DedupError::EmptyJurisdiction)
        );
        prop_assert_eq!(
            dedup_key(
                &DedupScope::Tenant {
                    tenant: tb,
                    jurisdiction: Jurisdiction("us".to_string()),
                },
                &content,
                &table,
            ),
            Err(DedupError::MissingScopeSecret)
        );
    }

    #[test]
    fn shared_bucket_refuses_local_and_conserves_references_across_isolated_scopes(
        content in any::<[u8; 32]>(),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        admits_a in 1usize..=6usize,
        admits_b in 1usize..=6usize,
        jurisdiction in arb_jurisdiction(),
    ) {
        let ta = make_tenant('a');
        let tb = make_tenant('b');
        let mut table = SecretTable::default();
        table.insert(ta.clone(), jurisdiction.clone(), ScopeSecret::new(secret_a));
        table.insert(tb.clone(), jurisdiction.clone(), ScopeSecret::new(secret_b));

        let scope_a = DedupScope::Tenant {
            tenant: ta,
            jurisdiction: jurisdiction.clone(),
        };
        let scope_b = DedupScope::Tenant {
            tenant: tb,
            jurisdiction,
        };

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        prop_assert_eq!(index.kind(), StoreKind::SharedBucket);
        prop_assert_eq!(
            index.admit(&DedupScope::Local, &content, &table),
            Err(DedupError::LocalScopeInSharedBucket)
        );
        prop_assert_eq!(
            index.release(&DedupScope::Local, &content, &table),
            Err(DedupError::LocalScopeInSharedBucket)
        );
        prop_assert!(index.is_empty());

        let first_a = index.admit(&scope_a, &content, &table).unwrap();
        prop_assert!(first_a.is_stored());
        for _ in 1..admits_a {
            let dup = index.admit(&scope_a, &content, &table).unwrap();
            prop_assert!(dup.is_deduplicated());
            prop_assert_eq!(dup.key(), first_a.key());
        }

        // Scope B cannot release scope A's object before admitting its own.
        prop_assert_eq!(
            index.release(&scope_b, &content, &table),
            Err(DedupError::UnknownObject)
        );

        let first_b = index.admit(&scope_b, &content, &table).unwrap();
        prop_assert!(first_b.is_stored());
        prop_assert_ne!(first_a.key(), first_b.key());
        for _ in 1..admits_b {
            let dup = index.admit(&scope_b, &content, &table).unwrap();
            prop_assert!(dup.is_deduplicated());
        }

        prop_assert_eq!(index.objects(), 2);
        prop_assert_eq!(index.total_references(), (admits_a + admits_b) as u64);

        // Drain scope A completely; scope B must remain completely untouched.
        for remaining in (1..admits_a).rev() {
            let rel = index.release(&scope_a, &content, &table).unwrap();
            prop_assert!(!rel.is_last_reference());
            prop_assert_eq!(rel.remaining(), remaining as u64);
        }
        let last_a = index.release(&scope_a, &content, &table).unwrap();
        prop_assert_eq!(last_a, Released::LastReference { key: first_a.key() });
        prop_assert!(!index.contains(&first_a.key()));
        prop_assert_eq!(index.references(&first_b.key()), admits_b as u64);
        prop_assert_eq!(index.total_references(), admits_b as u64);
    }

    #[test]
    fn deletion_eligibility_enforces_strict_fail_closed_precedence(
        content in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        has_ref in any::<bool>(),
        fence_proven in any::<bool>(),
        non_reuse_proven in any::<bool>(),
        registered in any::<bool>(),
    ) {
        let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
        let table = SecretTable::default();
        let key = dedup_key(&DedupScope::Local, &content, &table).unwrap();
        if has_ref {
            index.admit(&DedupScope::Local, &content, &table).unwrap();
        }

        let canonical = CanonicalId {
            content_id: content,
            payload_id,
        };
        let mut authority = GenerationAuthority::new();
        if registered {
            authority.register(canonical).unwrap();
        }
        if fence_proven {
            authority.attest_fence_proven();
        }
        if non_reuse_proven {
            authority.attest_non_reuse_proven();
        }

        let plan = deletion_eligibility(&index, &key, &authority, &canonical);
        if has_ref {
            prop_assert_eq!(plan, DeletionEligibility::Blocked(DeletionBlock::StillReferenced));
            prop_assert!(plan.is_blocked());
            prop_assert_eq!(plan.block().map(|b| b.class()), Some("still_referenced"));
        } else if !(fence_proven && non_reuse_proven) {
            prop_assert_eq!(plan, DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled));
            prop_assert_eq!(plan.block().map(|b| b.class()), Some("deletion_disabled"));
        } else if !registered {
            prop_assert_eq!(plan, DeletionEligibility::Blocked(DeletionBlock::NotLive));
            prop_assert_eq!(plan.block().map(|b| b.class()), Some("not_live"));
        } else {
            prop_assert_eq!(plan, DeletionEligibility::Eligible);
            prop_assert!(plan.is_eligible());
            prop_assert_eq!(plan.block(), None);
        }
    }
}
