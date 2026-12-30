//! Property-based audit tests for `id_store::dedup_scope` (#21506, #4405).
//!
//! Covers:
//! - Domain separation of `dedup_key` across `Local`, `Public`, and `Tenant`
//!   scopes, plus `ScopeSecret` debug redaction.
//! - `DedupIndex` admit/release reference-count state machine and observability
//!   invariants (`objects`, `is_empty`, `contains`, `references`, `total_references`).
//! - Fail-closed `StoreKind::SharedBucket` guards (`LocalScopeInSharedBucket`,
//!   `EmptyJurisdiction`, `MissingScopeSecret`, cross-scope `UnknownObject`).
//! - Strict `deletion_eligibility` precedence (`StillReferenced` >
//!   `DeletionDisabled` > `NotLive` > `Eligible`) and post-plan lease fencing.
//! - `SecretTable` multi-tenant / multi-jurisdiction model equivalence.

use std::collections::BTreeMap;

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupKey, DedupScope, DeletionBlock, DeletionEligibility,
    Released, ScopeSecret, ScopeSecrets, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

fn tenant_from_bytes(bytes: [u8; 16]) -> Result<TenantId, TestCaseError> {
    let mut encoded = String::with_capacity(32);
    for byte in bytes {
        encoded.push(char::from(HEX_LOWER[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX_LOWER[usize::from(byte & 0x0f)]));
    }
    TenantId::parse(&encoded).map_err(|err| {
        TestCaseError::fail(format!("valid 32-hex tenant id failed to parse: {err}"))
    })
}

fn fixed_tenant(nibble: u8) -> Result<TenantId, TestCaseError> {
    tenant_from_bytes([nibble; 16])
}

fn jurisdiction_strategy() -> impl Strategy<Value = Jurisdiction> {
    "[a-z]{2,6}(-[a-z0-9]{1,4})?".prop_map(Jurisdiction)
}

#[derive(Debug, Clone, Copy)]
enum IndexOp {
    Admit { scope_idx: u8, content_idx: u8 },
    Release { scope_idx: u8, content_idx: u8 },
}

fn index_op_strategy() -> impl Strategy<Value = IndexOp> {
    prop_oneof![
        (0u8..3, 0u8..4).prop_map(|(scope_idx, content_idx)| IndexOp::Admit {
            scope_idx,
            content_idx,
        }),
        (0u8..3, 0u8..4).prop_map(|(scope_idx, content_idx)| IndexOp::Release {
            scope_idx,
            content_idx,
        }),
    ]
}

proptest! {
    #[test]
    fn prop_dedup_key_domain_separation_and_secret_redaction(
        content1 in any::<[u8; 32]>(),
        content2 in any::<[u8; 32]>(),
        t1_bytes in any::<[u8; 16]>(),
        t2_bytes in any::<[u8; 16]>(),
        j1 in jurisdiction_strategy(),
        j2 in jurisdiction_strategy(),
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
    ) {
        let t1 = tenant_from_bytes(t1_bytes)?;
        let t2 = tenant_from_bytes(t2_bytes)?;

        let secret1 = ScopeSecret::new(s1);
        let redacted = format!("{secret1:?}");
        prop_assert_eq!(redacted, "ScopeSecret(..)");

        let mut table1 = SecretTable::default();
        table1.insert(t1.clone(), j1.clone(), ScopeSecret::new(s1));
        table1.insert(t2.clone(), j1.clone(), ScopeSecret::new(s1));
        table1.insert(t1.clone(), j2.clone(), ScopeSecret::new(s1));

        let scope_t1_j1 = DedupScope::Tenant {
            tenant: t1.clone(),
            jurisdiction: j1.clone(),
        };
        let scope_t2_j1 = DedupScope::Tenant {
            tenant: t2,
            jurisdiction: j1.clone(),
        };
        let scope_t1_j2 = DedupScope::Tenant {
            tenant: t1.clone(),
            jurisdiction: j2.clone(),
        };

        let Ok(k_local) = dedup_key(&DedupScope::Local, &content1, &table1) else {
            return Err(TestCaseError::fail("local dedup_key must succeed"));
        };
        let Ok(k_local_repeat) = dedup_key(&DedupScope::Local, &content1, &table1) else {
            return Err(TestCaseError::fail("local dedup_key repeat must succeed"));
        };
        prop_assert_eq!(k_local, k_local_repeat);

        let Ok(k_public) = dedup_key(&DedupScope::Public, &content1, &table1) else {
            return Err(TestCaseError::fail("public dedup_key must succeed"));
        };
        let Ok(k_t1_j1) = dedup_key(&scope_t1_j1, &content1, &table1) else {
            return Err(TestCaseError::fail("tenant dedup_key must succeed"));
        };
        let Ok(k_t1_j1_repeat) = dedup_key(&scope_t1_j1, &content1, &table1) else {
            return Err(TestCaseError::fail("tenant dedup_key repeat must succeed"));
        };
        prop_assert_eq!(k_t1_j1, k_t1_j1_repeat);

        // Distinct scope kinds must separate keys for identical content.
        prop_assert_ne!(k_local, k_public);
        prop_assert_ne!(k_local, k_t1_j1);
        prop_assert_ne!(k_public, k_t1_j1);

        // Distinct tenants must separate keys even under the same secret & jurisdiction.
        if t1_bytes != t2_bytes {
            let Ok(k_t2_j1) = dedup_key(&scope_t2_j1, &content1, &table1) else {
                return Err(TestCaseError::fail("second tenant dedup_key must succeed"));
            };
            prop_assert_ne!(k_t1_j1, k_t2_j1);
        }

        // Distinct jurisdictions must separate keys even under the same secret & tenant.
        if j1 != j2 {
            let Ok(k_t1_j2) = dedup_key(&scope_t1_j2, &content1, &table1) else {
                return Err(TestCaseError::fail("second jurisdiction dedup_key must succeed"));
            };
            prop_assert_ne!(k_t1_j1, k_t1_j2);
        }

        // Distinct secrets must separate keys for the same (tenant, jurisdiction, content).
        if s1 != s2 {
            let mut table2 = SecretTable::default();
            table2.insert(t1, j1, ScopeSecret::new(s2));
            let Ok(k_alt_secret) = dedup_key(&scope_t1_j1, &content1, &table2) else {
                return Err(TestCaseError::fail("alt secret dedup_key must succeed"));
            };
            prop_assert_ne!(k_t1_j1, k_alt_secret);
        }

        // Distinct content digests must separate keys in every scope.
        if content1 != content2 {
            let Ok(k_local_2) = dedup_key(&DedupScope::Local, &content2, &table1) else {
                return Err(TestCaseError::fail("local dedup_key(c2) must succeed"));
            };
            let Ok(k_public_2) = dedup_key(&DedupScope::Public, &content2, &table1) else {
                return Err(TestCaseError::fail("public dedup_key(c2) must succeed"));
            };
            let Ok(k_tenant_2) = dedup_key(&scope_t1_j1, &content2, &table1) else {
                return Err(TestCaseError::fail("tenant dedup_key(c2) must succeed"));
            };
            prop_assert_ne!(k_local, k_local_2);
            prop_assert_ne!(k_public, k_public_2);
            prop_assert_ne!(k_t1_j1, k_tenant_2);
        }
    }

    #[test]
    fn prop_dedup_index_refcount_state_machine_and_observability(
        use_shared in any::<bool>(),
        contents in prop::array::uniform4(any::<[u8; 32]>()),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        ops in prop::collection::vec(index_op_strategy(), 0..48),
    ) {
        let tenant_a = fixed_tenant(0xaa)?;
        let tenant_b = fixed_tenant(0xbb)?;
        let eu = Jurisdiction(String::from("eu"));

        let mut secrets = SecretTable::default();
        secrets.insert(tenant_a.clone(), eu.clone(), ScopeSecret::new(secret_a));
        secrets.insert(tenant_b.clone(), eu.clone(), ScopeSecret::new(secret_b));

        let kind = if use_shared {
            StoreKind::SharedBucket
        } else {
            StoreKind::LocalSingleUser
        };
        let scopes = if use_shared {
            [
                DedupScope::Tenant {
                    tenant: tenant_a,
                    jurisdiction: eu.clone(),
                },
                DedupScope::Tenant {
                    tenant: tenant_b,
                    jurisdiction: eu,
                },
                DedupScope::Public,
            ]
        } else {
            [
                DedupScope::Local,
                DedupScope::Tenant {
                    tenant: tenant_a,
                    jurisdiction: eu,
                },
                DedupScope::Public,
            ]
        };

        let mut index = DedupIndex::new(kind);
        let mut model: BTreeMap<DedupKey, u64> = BTreeMap::new();
        prop_assert_eq!(index.kind(), kind);
        prop_assert!(index.is_empty());
        prop_assert_eq!(index.objects(), 0);
        prop_assert_eq!(index.total_references(), 0);

        for op in ops {
            match op {
                IndexOp::Admit {
                    scope_idx,
                    content_idx,
                } => {
                    let scope = &scopes[usize::from(scope_idx)];
                    let content = &contents[usize::from(content_idx)];
                    let Ok(expected_key) = dedup_key(scope, content, &secrets) else {
                        return Err(TestCaseError::fail("expected valid dedup_key"));
                    };
                    let Ok(admitted) = index.admit(scope, content, &secrets) else {
                        return Err(TestCaseError::fail("valid admit must succeed"));
                    };
                    prop_assert_eq!(admitted.key(), expected_key);

                    let count = model.entry(expected_key).or_insert(0);
                    *count += 1;
                    if *count == 1 {
                        prop_assert_eq!(admitted, Admitted::Stored(expected_key));
                        prop_assert!(admitted.is_stored());
                        prop_assert!(!admitted.is_deduplicated());
                    } else {
                        prop_assert_eq!(admitted, Admitted::Deduplicated(expected_key));
                        prop_assert!(!admitted.is_stored());
                        prop_assert!(admitted.is_deduplicated());
                    }
                    prop_assert!(index.contains(&expected_key));
                    prop_assert_eq!(index.references(&expected_key), *count);
                }
                IndexOp::Release {
                    scope_idx,
                    content_idx,
                } => {
                    let scope = &scopes[usize::from(scope_idx)];
                    let content = &contents[usize::from(content_idx)];
                    let Ok(expected_key) = dedup_key(scope, content, &secrets) else {
                        return Err(TestCaseError::fail("expected valid dedup_key"));
                    };
                    let outcome = index.release(scope, content, &secrets);
                    match model.get_mut(&expected_key) {
                        None => {
                            prop_assert_eq!(outcome.as_ref().err(), Some(&DedupError::UnknownObject));
                            if let Err(err) = outcome {
                                prop_assert_eq!(err.class(), "unknown_object");
                            }
                            prop_assert!(!index.contains(&expected_key));
                            prop_assert_eq!(index.references(&expected_key), 0);
                        }
                        Some(count) if *count > 1 => {
                            *count -= 1;
                            let remaining = *count;
                            let Ok(released) = outcome else {
                                return Err(TestCaseError::fail("release with refs > 1 must succeed"));
                            };
                            prop_assert_eq!(released, Released::StillReferenced { remaining });
                            prop_assert!(!released.is_last_reference());
                            prop_assert_eq!(released.remaining(), remaining);
                            prop_assert!(index.contains(&expected_key));
                            prop_assert_eq!(index.references(&expected_key), remaining);
                        }
                        Some(_) => {
                            model.remove(&expected_key);
                            let Ok(released) = outcome else {
                                return Err(TestCaseError::fail("final release must succeed"));
                            };
                            prop_assert_eq!(released, Released::LastReference { key: expected_key });
                            prop_assert!(released.is_last_reference());
                            prop_assert_eq!(released.remaining(), 0);
                            prop_assert!(!index.contains(&expected_key));
                            prop_assert_eq!(index.references(&expected_key), 0);
                        }
                    }
                }
            }

            prop_assert_eq!(index.objects(), model.len());
            prop_assert_eq!(index.is_empty(), model.is_empty());
            let expected_total: u64 = model.values().copied().sum();
            prop_assert_eq!(index.total_references(), expected_total);
        }
    }

    #[test]
    fn prop_shared_bucket_fail_closed_and_cross_scope_isolation(
        content in any::<[u8; 32]>(),
        t1_bytes in any::<[u8; 16]>(),
        t2_bytes in any::<[u8; 16]>(),
        jurisdiction in jurisdiction_strategy(),
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(t1_bytes != t2_bytes);
        let t1 = tenant_from_bytes(t1_bytes)?;
        let t2 = tenant_from_bytes(t2_bytes)?;

        let mut secrets = SecretTable::default();
        secrets.insert(t1.clone(), jurisdiction.clone(), ScopeSecret::new(s1));
        secrets.insert(t2.clone(), jurisdiction.clone(), ScopeSecret::new(s2));
        // Even if a table somehow contains an empty-jurisdiction entry, dedup_key must refuse it.
        secrets.insert(t1.clone(), Jurisdiction(String::new()), ScopeSecret::new(s1));

        let mut index = DedupIndex::new(StoreKind::SharedBucket);

        // Local scope is rejected on both admit and release in a shared bucket.
        let local_admit = index.admit(&DedupScope::Local, &content, &secrets);
        prop_assert_eq!(local_admit.as_ref().err(), Some(&DedupError::LocalScopeInSharedBucket));
        if let Err(err) = local_admit {
            prop_assert_eq!(err.class(), "local_scope_in_shared_bucket");
            prop_assert!(!err.to_string().is_empty());
        }
        let local_release = index.release(&DedupScope::Local, &content, &secrets);
        prop_assert_eq!(local_release, Err(DedupError::LocalScopeInSharedBucket));

        // Empty jurisdiction is rejected fail-closed.
        let empty_scope = DedupScope::Tenant {
            tenant: t1.clone(),
            jurisdiction: Jurisdiction(String::new()),
        };
        let empty_key = dedup_key(&empty_scope, &content, &secrets);
        prop_assert_eq!(empty_key.as_ref().err(), Some(&DedupError::EmptyJurisdiction));
        if let Err(err) = empty_key {
            prop_assert_eq!(err.class(), "empty_jurisdiction");
            prop_assert!(!err.to_string().is_empty());
        }
        prop_assert_eq!(
            index.admit(&empty_scope, &content, &secrets),
            Err(DedupError::EmptyJurisdiction)
        );
        prop_assert_eq!(
            index.release(&empty_scope, &content, &secrets),
            Err(DedupError::EmptyJurisdiction)
        );

        // Missing secret is rejected fail-closed.
        let missing_scope = DedupScope::Tenant {
            tenant: t1.clone(),
            jurisdiction: Jurisdiction(format!("{}-unprovisioned", jurisdiction.0)),
        };
        let missing_key = dedup_key(&missing_scope, &content, &secrets);
        prop_assert_eq!(missing_key.as_ref().err(), Some(&DedupError::MissingScopeSecret));
        if let Err(err) = missing_key {
            prop_assert_eq!(err.class(), "missing_scope_secret");
            prop_assert!(!err.to_string().is_empty());
        }
        prop_assert_eq!(
            index.admit(&missing_scope, &content, &secrets),
            Err(DedupError::MissingScopeSecret)
        );
        prop_assert_eq!(
            index.release(&missing_scope, &content, &secrets),
            Err(DedupError::MissingScopeSecret)
        );

        // Cross-scope release isolation: t1 admits; t2 and Public cannot release t1's copy.
        let scope_t1 = DedupScope::Tenant {
            tenant: t1,
            jurisdiction: jurisdiction.clone(),
        };
        let scope_t2 = DedupScope::Tenant {
            tenant: t2,
            jurisdiction,
        };
        let Ok(admitted) = index.admit(&scope_t1, &content, &secrets) else {
            return Err(TestCaseError::fail("t1 admit must succeed"));
        };
        prop_assert_eq!(
            index.release(&scope_t2, &content, &secrets),
            Err(DedupError::UnknownObject)
        );
        prop_assert_eq!(
            index.release(&DedupScope::Public, &content, &secrets),
            Err(DedupError::UnknownObject)
        );
        prop_assert_eq!(index.references(&admitted.key()), 1);
        prop_assert_eq!(index.objects(), 1);
    }

    #[test]
    fn prop_deletion_eligibility_precedence_and_post_plan_lease_gate(
        content in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        lease_holder in any::<[u8; 32]>(),
        secret in any::<[u8; 32]>(),
        lease_expiry in 2u64..1000,
        ref_count in 0u8..4,
        fence_proven in any::<bool>(),
        non_reuse_proven in any::<bool>(),
        registered in any::<bool>(),
        already_fenced in any::<bool>(),
    ) {
        let tenant = fixed_tenant(0x11)?;
        let eu = Jurisdiction(String::from("eu"));
        let scope = DedupScope::Tenant {
            tenant: tenant.clone(),
            jurisdiction: eu.clone(),
        };
        let mut secrets = SecretTable::default();
        secrets.insert(tenant, eu, ScopeSecret::new(secret));

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let Ok(key) = dedup_key(&scope, &content, &secrets) else {
            return Err(TestCaseError::fail("valid dedup_key expected"));
        };
        for _ in 0..ref_count {
            let Ok(admitted) = index.admit(&scope, &content, &secrets) else {
                return Err(TestCaseError::fail("admit must succeed"));
            };
            prop_assert_eq!(admitted.key(), key);
        }

        let canonical = CanonicalId {
            content_id: content,
            payload_id,
        };
        let mut authority = GenerationAuthority::new();
        if registered && authority.register(canonical).is_err() {
            return Err(TestCaseError::fail("fresh register must succeed"));
        }
        if fence_proven {
            authority.attest_fence_proven();
        }
        if non_reuse_proven {
            authority.attest_non_reuse_proven();
        }
        let fenced_now = registered && fence_proven && non_reuse_proven && already_fenced;
        if fenced_now && authority.fence_tombstone(&canonical, 1).is_err() {
            return Err(TestCaseError::fail("fencing live proven generation must succeed"));
        }

        let plan = deletion_eligibility(&index, &key, &authority, &canonical);

        if ref_count > 0 {
            prop_assert_eq!(plan, DeletionEligibility::Blocked(DeletionBlock::StillReferenced));
            prop_assert!(plan.is_blocked());
            prop_assert!(!plan.is_eligible());
            prop_assert_eq!(plan.block(), Some(DeletionBlock::StillReferenced));
            prop_assert_eq!(DeletionBlock::StillReferenced.class(), "still_referenced");
        } else if !(fence_proven && non_reuse_proven) {
            prop_assert_eq!(plan, DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled));
            prop_assert!(plan.is_blocked());
            prop_assert!(!plan.is_eligible());
            prop_assert_eq!(plan.block(), Some(DeletionBlock::DeletionDisabled));
            prop_assert_eq!(DeletionBlock::DeletionDisabled.class(), "deletion_disabled");
        } else if !registered || fenced_now {
            prop_assert_eq!(plan, DeletionEligibility::Blocked(DeletionBlock::NotLive));
            prop_assert!(plan.is_blocked());
            prop_assert!(!plan.is_eligible());
            prop_assert_eq!(plan.block(), Some(DeletionBlock::NotLive));
            prop_assert_eq!(DeletionBlock::NotLive.class(), "not_live");
        } else {
            prop_assert_eq!(plan, DeletionEligibility::Eligible);
            prop_assert!(plan.is_eligible());
            prop_assert!(!plan.is_blocked());
            prop_assert_eq!(plan.block(), None);

            // Even after an Eligible plan, acquiring a lease must block fencing before expiry.
            if authority
                .acquire_lease(&canonical, lease_holder, lease_expiry)
                .is_err()
            {
                return Err(TestCaseError::fail("lease acquisition on live generation must succeed"));
            }
            prop_assert!(authority.fence_tombstone(&canonical, lease_expiry - 1).is_err());
            prop_assert!(authority.fence_tombstone(&canonical, lease_expiry).is_ok());
        }
    }

    #[test]
    fn prop_secret_table_model_equivalence(
        entries in prop::collection::vec((0u8..4, 0u8..4, any::<[u8; 32]>()), 0..40),
    ) {
        let tenants = [
            fixed_tenant(0x01)?,
            fixed_tenant(0x02)?,
            fixed_tenant(0x03)?,
            fixed_tenant(0x04)?,
        ];
        let jurisdictions = [
            Jurisdiction(String::from("eu")),
            Jurisdiction(String::from("us")),
            Jurisdiction(String::from("jp")),
            Jurisdiction(String::from("uk")),
        ];

        let mut table = SecretTable::default();
        let mut model: BTreeMap<(TenantId, Jurisdiction), [u8; 32]> = BTreeMap::new();

        prop_assert!(table.is_empty());
        prop_assert_eq!(table.len(), 0);

        for (t_idx, j_idx, secret_bytes) in entries {
            let tenant = tenants[usize::from(t_idx)].clone();
            let jurisdiction = jurisdictions[usize::from(j_idx)].clone();

            table.insert(tenant.clone(), jurisdiction.clone(), ScopeSecret::new(secret_bytes));
            model.insert((tenant, jurisdiction), secret_bytes);

            prop_assert_eq!(table.len(), model.len());
            prop_assert_eq!(table.is_empty(), model.is_empty());

            for t in &tenants {
                for j in &jurisdictions {
                    let expected = model.get(&(t.clone(), j.clone())).copied();
                    prop_assert_eq!(table.contains(t, j), expected.is_some());
                    prop_assert_eq!(table.secret(t, j), expected.map(ScopeSecret::new));
                }
            }
        }
    }
}
