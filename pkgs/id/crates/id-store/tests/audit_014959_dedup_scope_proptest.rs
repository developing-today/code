#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::dedup_scope` (`dedup_key`, `DedupIndex`,
//! `SecretTable`, and cross-scope isolation).

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, Released, ScopeSecret, SecretTable, StoreKind,
    dedup_key,
};
use proptest::prelude::*;

fn tenant_from_hex_char(c: char) -> TenantId {
    TenantId::parse(&c.to_string().repeat(32)).unwrap()
}

proptest! {
    #[test]
    fn shared_bucket_rejects_local_scope(content in any::<[u8; 32]>()) {
        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let secrets = SecretTable::default();
        let err = index.admit(&DedupScope::Local, &content, &secrets).unwrap_err();
        prop_assert_eq!(err, DedupError::LocalScopeInSharedBucket);
        prop_assert!(index.is_empty());
    }

    #[test]
    fn tenant_scope_rejects_empty_jurisdiction_and_missing_secret(
        content in any::<[u8; 32]>(),
        jur in "[a-z]{2,6}",
    ) {
        let tenant = tenant_from_hex_char('a');
        let secrets = SecretTable::default();

        let empty_scope = DedupScope::Tenant {
            tenant: tenant.clone(),
            jurisdiction: Jurisdiction(String::new()),
        };
        prop_assert_eq!(
            dedup_key(&empty_scope, &content, &secrets).unwrap_err(),
            DedupError::EmptyJurisdiction
        );

        let missing_secret_scope = DedupScope::Tenant {
            tenant,
            jurisdiction: Jurisdiction(jur),
        };
        prop_assert_eq!(
            dedup_key(&missing_secret_scope, &content, &secrets).unwrap_err(),
            DedupError::MissingScopeSecret
        );
    }

    #[test]
    fn scope_isolation_produces_distinct_keys_for_same_content(
        content in any::<[u8; 32]>(),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
    ) {
        let ta = tenant_from_hex_char('a');
        let tb = tenant_from_hex_char('b');
        let eu = Jurisdiction("eu".to_owned());
        let us = Jurisdiction("us".to_owned());

        let mut secrets = SecretTable::default();
        secrets.insert(ta.clone(), eu.clone(), ScopeSecret::new(secret_a));
        secrets.insert(tb.clone(), eu.clone(), ScopeSecret::new(secret_b));
        secrets.insert(ta.clone(), us.clone(), ScopeSecret::new(secret_a));
        prop_assert_eq!(secrets.len(), 3);
        prop_assert!(!secrets.is_empty());

        let k_local = dedup_key(&DedupScope::Local, &content, &secrets).unwrap();
        let k_public = dedup_key(&DedupScope::Public, &content, &secrets).unwrap();
        let k_ta_eu = dedup_key(
            &DedupScope::Tenant {
                tenant: ta.clone(),
                jurisdiction: eu.clone(),
            },
            &content,
            &secrets,
        )
        .unwrap();
        let k_tb_eu = dedup_key(
            &DedupScope::Tenant {
                tenant: tb,
                jurisdiction: eu,
            },
            &content,
            &secrets,
        )
        .unwrap();
        let k_ta_us = dedup_key(
            &DedupScope::Tenant {
                tenant: ta,
                jurisdiction: us,
            },
            &content,
            &secrets,
        )
        .unwrap();

        prop_assert_ne!(k_local, k_public);
        prop_assert_ne!(k_public, k_ta_eu);
        prop_assert_ne!(k_ta_eu, k_tb_eu);
        prop_assert_ne!(k_ta_eu, k_ta_us);
    }

    #[test]
    fn admit_and_release_preserve_reference_count_invariants(
        content in any::<[u8; 32]>(),
        secret in any::<[u8; 32]>(),
        admit_count in 1usize..12,
    ) {
        let tenant = tenant_from_hex_char('c');
        let jur = Jurisdiction("us".to_owned());
        let scope = DedupScope::Tenant {
            tenant: tenant.clone(),
            jurisdiction: jur.clone(),
        };
        let mut secrets = SecretTable::default();
        secrets.insert(tenant, jur, ScopeSecret::new(secret));

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let first = index.admit(&scope, &content, &secrets).unwrap();
        prop_assert!(first.is_stored());
        let key = first.key();

        for _ in 1..admit_count {
            let dup = index.admit(&scope, &content, &secrets).unwrap();
            prop_assert_eq!(dup, Admitted::Deduplicated(key));
        }
        prop_assert_eq!(index.objects(), 1);
        prop_assert_eq!(index.references(&key), admit_count as u64);
        prop_assert_eq!(index.total_references(), admit_count as u64);

        for remaining in (1..admit_count).rev() {
            let rel = index.release(&scope, &content, &secrets).unwrap();
            prop_assert_eq!(
                rel,
                Released::StillReferenced {
                    key,
                    remaining: remaining as u64,
                }
            );
        }
        let final_rel = index.release(&scope, &content, &secrets).unwrap();
        prop_assert_eq!(final_rel, Released::Unreferenced(key));
        prop_assert!(index.is_empty());
        prop_assert_eq!(
            index.release(&scope, &content, &secrets).unwrap_err(),
            DedupError::UnknownObject
        );
    }
}
