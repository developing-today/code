//! Property-based audit tests for `id_store::dedup_scope` (#21506, IDEA-0560).
//!
//! Validates cryptographic domain separation across Local/Public/Tenant scopes,
//! `ScopeSecret` debug redaction, error boundaries, `DedupIndex` reference-count
//! conservation and cross-scope release isolation, `SecretTable` lookup invariants,
//! and fail-closed `deletion_eligibility` precedence against `GenerationAuthority`.

use std::collections::BTreeMap;

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released,
    ScopeSecret, ScopeSecrets, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn make_tenant(hex_digit: char) -> Result<TenantId, TestCaseError> {
    let raw: String = std::iter::repeat_n(hex_digit, 32).collect();
    TenantId::parse(&raw)
        .map_err(|err| TestCaseError::fail(format!("parse TenantId({hex_digit}): {err}")))
}

fn arb_hex_digit() -> impl Strategy<Value = char> {
    prop::sample::select(vec![
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
    ])
}

fn arb_jurisdiction() -> impl Strategy<Value = String> {
    "[a-z]{2,8}"
}

proptest! {
    #[test]
    fn dedup_key_domain_separation_and_secret_redaction(
        content in any::<[u8; 32]>(),
        sec_a in any::<[u8; 32]>(),
        sec_b in any::<[u8; 32]>(),
        j1 in arb_jurisdiction(),
        j2 in arb_jurisdiction(),
    ) {
        prop_assume!(j1 != j2);
        let t_a = make_tenant('a')?;
        let t_b = make_tenant('b')?;
        let jur1 = Jurisdiction(j1);
        let jur2 = Jurisdiction(j2);

        let secret_a = ScopeSecret::new(sec_a);
        let secret_b = ScopeSecret::new(sec_b);
        prop_assert_eq!(format!("{secret_a:?}"), "ScopeSecret(..)");
        prop_assert_eq!(format!("{secret_b:?}"), "ScopeSecret(..)");

        let mut table = SecretTable::default();
        table.insert(t_a.clone(), jur1.clone(), secret_a.clone());
        table.insert(t_b.clone(), jur1.clone(), secret_b);
        table.insert(t_a.clone(), jur2.clone(), secret_a);

        let s_local = DedupScope::Local;
        let s_public = DedupScope::Public;
        let s_ta_j1 = DedupScope::Tenant {
            tenant: t_a.clone(),
            jurisdiction: jur1.clone(),
        };
        let s_tb_j1 = DedupScope::Tenant {
            tenant: t_b,
            jurisdiction: jur1,
        };
        let s_ta_j2 = DedupScope::Tenant {
            tenant: t_a,
            jurisdiction: jur2,
        };

        let k_local = dedup_key(&s_local, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("local key: {err}")))?;
        let k_local_2 = dedup_key(&s_local, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("local key 2: {err}")))?;
        prop_assert_eq!(k_local, k_local_2);

        let k_public = dedup_key(&s_public, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("public key: {err}")))?;
        let k_ta_j1 = dedup_key(&s_ta_j1, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("ta j1 key: {err}")))?;
        let k_tb_j1 = dedup_key(&s_tb_j1, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("tb j1 key: {err}")))?;
        let k_ta_j2 = dedup_key(&s_ta_j2, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("ta j2 key: {err}")))?;

        let keys = [k_local, k_public, k_ta_j1, k_tb_j1, k_ta_j2];
        for i in 0..keys.len() {
            for j in (i + 1)..keys.len() {
                prop_assert_ne!(keys[i], keys[j]);
            }
        }
    }

    #[test]
    fn dedup_key_and_index_error_boundaries(
        content in any::<[u8; 32]>(),
        digit in arb_hex_digit(),
        jur in arb_jurisdiction(),
    ) {
        let t = make_tenant(digit)?;
        let empty_secrets = SecretTable::default();

        let empty_jur_scope = DedupScope::Tenant {
            tenant: t.clone(),
            jurisdiction: Jurisdiction(String::new()),
        };
        prop_assert_eq!(
            dedup_key(&empty_jur_scope, &content, &empty_secrets),
            Err(DedupError::EmptyJurisdiction)
        );

        let valid_jur_scope = DedupScope::Tenant {
            tenant: t,
            jurisdiction: Jurisdiction(jur),
        };
        prop_assert_eq!(
            dedup_key(&valid_jur_scope, &content, &empty_secrets),
            Err(DedupError::MissingScopeSecret)
        );

        let mut shared = DedupIndex::new(StoreKind::SharedBucket);
        prop_assert_eq!(shared.kind(), StoreKind::SharedBucket);
        prop_assert_eq!(
            shared.admit(&DedupScope::Local, &content, &empty_secrets),
            Err(DedupError::LocalScopeInSharedBucket)
        );
        prop_assert_eq!(
            shared.release(&DedupScope::Local, &content, &empty_secrets),
            Err(DedupError::LocalScopeInSharedBucket)
        );

        for err in [
            DedupError::LocalScopeInSharedBucket,
            DedupError::EmptyJurisdiction,
            DedupError::MissingScopeSecret,
            DedupError::UnknownObject,
        ] {
            prop_assert!(!err.class().is_empty());
            prop_assert!(!err.to_string().is_empty());
        }
    }

    #[test]
    fn admit_release_refcount_conservation_and_scope_isolation(
        content in any::<[u8; 32]>(),
        sec_a in any::<[u8; 32]>(),
        sec_b in any::<[u8; 32]>(),
        admits_a in 1usize..=20usize,
        extra_releases_a in 0usize..=6usize,
        admits_b in 1usize..=10usize,
    ) {
        let t_a = make_tenant('a')?;
        let t_b = make_tenant('b')?;
        let jur = Jurisdiction(String::from("eu"));

        let mut table = SecretTable::default();
        table.insert(t_a.clone(), jur.clone(), ScopeSecret::new(sec_a));
        table.insert(t_b.clone(), jur.clone(), ScopeSecret::new(sec_b));

        let scope_a = DedupScope::Tenant {
            tenant: t_a,
            jurisdiction: jur.clone(),
        };
        let scope_b = DedupScope::Tenant {
            tenant: t_b,
            jurisdiction: jur,
        };

        let mut index = DedupIndex::new(StoreKind::SharedBucket);

        let mut key_a = None;
        for step in 0..admits_a {
            let outcome = index
                .admit(&scope_a, &content, &table)
                .map_err(|err| TestCaseError::fail(format!("admit_a {step}: {err}")))?;
            if step == 0 {
                prop_assert!(outcome.is_stored());
                prop_assert!(!outcome.is_deduplicated());
                key_a = Some(outcome.key());
            } else {
                prop_assert!(!outcome.is_stored());
                prop_assert!(outcome.is_deduplicated());
                prop_assert_eq!(Some(outcome.key()), key_a);
            }
        }
        let key_a = key_a.ok_or_else(|| TestCaseError::fail("missing key_a"))?;

        let mut key_b = None;
        for step in 0..admits_b {
            let outcome = index
                .admit(&scope_b, &content, &table)
                .map_err(|err| TestCaseError::fail(format!("admit_b {step}: {err}")))?;
            if step == 0 {
                prop_assert!(outcome.is_stored());
                key_b = Some(outcome.key());
            } else {
                prop_assert!(outcome.is_deduplicated());
            }
        }
        let key_b = key_b.ok_or_else(|| TestCaseError::fail("missing key_b"))?;
        prop_assert_ne!(key_a, key_b);
        prop_assert_eq!(index.objects(), 2);

        let admits_a_u64 = u64::try_from(admits_a).unwrap_or(u64::MAX);
        let admits_b_u64 = u64::try_from(admits_b).unwrap_or(u64::MAX);
        prop_assert_eq!(index.references(&key_a), admits_a_u64);
        prop_assert_eq!(index.references(&key_b), admits_b_u64);
        prop_assert_eq!(index.total_references(), admits_a_u64 + admits_b_u64);

        for step in 0..admits_a {
            let released = index
                .release(&scope_a, &content, &table)
                .map_err(|err| TestCaseError::fail(format!("release_a {step}: {err}")))?;
            let rem = admits_a_u64 - u64::try_from(step + 1).unwrap_or(0);
            if rem > 0 {
                prop_assert_eq!(released, Released::StillReferenced { remaining: rem });
                prop_assert!(!released.is_last_reference());
                prop_assert_eq!(released.remaining(), rem);
            } else {
                prop_assert_eq!(released, Released::LastReference { key: key_a });
                prop_assert!(released.is_last_reference());
                prop_assert_eq!(released.remaining(), 0);
            }
            // Scope B is untouched throughout Scope A's releases.
            prop_assert_eq!(index.references(&key_b), admits_b_u64);
        }

        prop_assert!(!index.contains(&key_a));
        prop_assert_eq!(index.references(&key_a), 0);
        prop_assert_eq!(index.objects(), 1);

        for _ in 0..extra_releases_a {
            prop_assert_eq!(
                index.release(&scope_a, &content, &table),
                Err(DedupError::UnknownObject)
            );
            prop_assert_eq!(index.references(&key_b), admits_b_u64);
        }
    }

    #[test]
    fn secret_table_insert_lookup_len_and_contains_invariants(
        entries in prop::collection::vec((arb_hex_digit(), arb_jurisdiction(), any::<[u8; 32]>()), 0..=24),
    ) {
        let mut table = SecretTable::default();
        let mut model: BTreeMap<(TenantId, Jurisdiction), ScopeSecret> = BTreeMap::new();

        prop_assert!(table.is_empty());
        prop_assert_eq!(table.len(), 0);

        for (digit, jur_str, bytes) in entries {
            let t = make_tenant(digit)?;
            let jur = Jurisdiction(jur_str);
            let sec = ScopeSecret::new(bytes);
            table.insert(t.clone(), jur.clone(), sec.clone());
            model.insert((t, jur), sec);
        }

        prop_assert_eq!(table.len(), model.len());
        prop_assert_eq!(table.is_empty(), model.is_empty());

        for ((t, jur), expected) in &model {
            prop_assert!(table.contains(t, jur));
            let secret = table.secret(t, jur);
            prop_assert_eq!(secret.as_ref(), Some(expected));
        }
    }

    #[test]
    fn deletion_eligibility_fail_closed_precedence(
        content in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        other_content in any::<[u8; 32]>(),
        fence_proven in any::<bool>(),
        non_reuse_proven in any::<bool>(),
    ) {
        prop_assume!(content != other_content);
        let canonical = CanonicalId {
            content_id: content,
            payload_id,
        };
        let other_canonical = CanonicalId {
            content_id: other_content,
            payload_id,
        };

        let table = SecretTable::default();
        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let admitted = index
            .admit(&DedupScope::Public, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("admit public: {err}")))?;
        let key = admitted.key();

        let mut authority = GenerationAuthority::new();
        authority
            .register(canonical)
            .map_err(|err| TestCaseError::fail(format!("register canonical: {err}")))?;
        if fence_proven {
            authority.attest_fence_proven();
        }
        if non_reuse_proven {
            authority.attest_non_reuse_proven();
        }

        // Still referenced always takes highest precedence.
        let while_ref = deletion_eligibility(&index, &key, &authority, &canonical);
        prop_assert_eq!(
            while_ref,
            DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
        );
        prop_assert!(while_ref.is_blocked());
        prop_assert!(!while_ref.is_eligible());
        prop_assert_eq!(while_ref.block(), Some(DeletionBlock::StillReferenced));
        prop_assert_eq!(DeletionBlock::StillReferenced.class(), "still_referenced");

        let _ = index
            .release(&DedupScope::Public, &content, &table)
            .map_err(|err| TestCaseError::fail(format!("release public: {err}")))?;

        let after_release = deletion_eligibility(&index, &key, &authority, &canonical);
        if !(fence_proven && non_reuse_proven) {
            prop_assert_eq!(
                after_release,
                DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
            );
            prop_assert_eq!(DeletionBlock::DeletionDisabled.class(), "deletion_disabled");
        } else {
            prop_assert_eq!(after_release, DeletionEligibility::Eligible);
            prop_assert!(after_release.is_eligible());
            prop_assert!(!after_release.is_blocked());
            prop_assert_eq!(after_release.block(), None);

            let unknown_live = deletion_eligibility(&index, &key, &authority, &other_canonical);
            prop_assert_eq!(
                unknown_live,
                DeletionEligibility::Blocked(DeletionBlock::NotLive)
            );
            prop_assert_eq!(DeletionBlock::NotLive.class(), "not_live");
        }
    }

    #[test]
    fn total_references_equals_sum_across_distinct_objects(
        items in prop::collection::vec((any::<[u8; 32]>(), 1usize..=5usize), 0..=16),
    ) {
        let table = SecretTable::default();
        let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
        let mut expected_total: u64 = 0;

        for (digest, count) in items {
            for _ in 0..count {
                let admitted = index
                    .admit(&DedupScope::Local, &digest, &table)
                    .map_err(|err| TestCaseError::fail(format!("admit local: {err}")))?;
                prop_assert!(matches!(admitted, Admitted::Stored(_) | Admitted::Deduplicated(_)));
                expected_total = expected_total.saturating_add(1);
            }
        }

        prop_assert_eq!(index.total_references(), expected_total);
        prop_assert_eq!(index.is_empty(), expected_total == 0);
    }
}
