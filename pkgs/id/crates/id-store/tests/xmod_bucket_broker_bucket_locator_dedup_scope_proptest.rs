//! Cross-module property-based integration tests spanning `bucket_locator`,
//! `bucket_broker`, and `dedup_scope` (Refs #4405).
//!
//! These properties exercise end-to-end invariants across:
//! 1. `LocatorBook` tenant-scoped locators bridged via `ObjectKey::from_locator`
//!    into `BucketBroker<MemoryStorage>` CRUD and cross-tenant isolation.
//! 2. `LocatorBook::rotate_key` epoch progression, foreign-locator invalidation,
//!    owner plaintext vs. co-tenant ciphertext visibility, and disjoint re-keyed
//!    `ObjectKey` derivation.
//! 3. `BucketBroker` fail-closed authorization (`MissingIsolation`, wrong trust
//!    domain, ungranted operations, and post-`revoke` denial).
//! 4. `DedupIndex` `SharedBucket` rejection of `DedupScope::Local`, cross-scope
//!    key isolation across `(tenant, jurisdiction)` and `Public`, and fail-closed
//!    `EmptyJurisdiction` / `MissingScopeSecret` checks.
//! 5. `DedupIndex::admit` / `release` reference-count parity and cross-scope
//!    `UnknownObject` rejection.
//! 6. `deletion_eligibility` fail-closed precedence across `StillReferenced`,
//!    `DeletionDisabled`, `NotLive`, and `Eligible`.

use std::fmt::Write as _;

use id_core::graph::attribute::TenantId as CoreTenantId;
use id_core::residency::Jurisdiction;
use id_store::bucket_broker::{
    BrokerError, BrokerRequest, BucketBroker, BucketOp, BucketRef, MemoryStorage, ObjectKey,
    TrustMode,
};
use id_store::bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released,
    ScopeSecret, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};
use proptest::prelude::*;

fn core_tenant_from_bytes(bytes: [u8; 16]) -> Result<CoreTenantId, TestCaseError> {
    let mut hex_str = String::with_capacity(32);
    for byte in bytes {
        write!(&mut hex_str, "{byte:02x}")
            .map_err(|err| TestCaseError::fail(format!("hex format failed: {err}")))?;
    }
    CoreTenantId::parse(&hex_str)
        .map_err(|err| TestCaseError::fail(format!("TenantId::parse failed: {err}")))
}

fn new_broker(
    trust_domain: &str,
    mode: TrustMode,
) -> Result<BucketBroker<MemoryStorage>, TestCaseError> {
    let bucket = BucketRef {
        bucket_id: "xmod-shared-bucket".to_owned(),
        trust_domain: trust_domain.to_owned(),
        mode,
    };
    BucketBroker::new(bucket, MemoryStorage::new())
        .map_err(|err| TestCaseError::fail(format!("BucketBroker::new failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Bridging `LocatorBook::put` -> `ObjectKey::from_locator` -> `BucketBroker`
    /// preserves CRUD round-trip for the owning tenant while keeping another
    /// tenant's namespace isolated even when both store the same `ContentId`.
    #[test]
    fn locator_to_broker_round_trip_and_cross_tenant_isolation(
        tenant_a in 1_u64..10_000,
        tenant_delta in 1_u64..10_000,
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        content_id in any::<[u8; 32]>(),
        payload_a in proptest::collection::vec(any::<u8>(), 0..256),
        payload_b in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        prop_assume!(key_a != key_b);
        let tenant_b = tenant_a.saturating_add(tenant_delta);

        let mut book = LocatorBook::new();
        book.register_tenant(tenant_a, BucketKey::from_bytes(key_a));
        book.register_tenant(tenant_b, BucketKey::from_bytes(key_b));

        let loc_a = book
            .put(tenant_a, content_id, &payload_a)
            .map_err(|err| TestCaseError::fail(format!("book.put(a) failed: {err}")))?;
        let loc_b = book
            .put(tenant_b, content_id, &payload_b)
            .map_err(|err| TestCaseError::fail(format!("book.put(b) failed: {err}")))?;

        // Distinct tenant keys produce distinct locators for identical content.
        prop_assert_ne!(loc_a.as_bytes(), loc_b.as_bytes());
        prop_assert_eq!(book.resolve(tenant_b, &loc_a), Err(LocatorError::ForeignLocator));
        prop_assert_eq!(book.resolve(tenant_a, &loc_b), Err(LocatorError::ForeignLocator));

        let mut broker = new_broker("domain-primary", TrustMode::BrokeredUntrusted)?;
        broker.register_tenant(tenant_a, "domain-primary");
        broker.register_tenant(tenant_b, "domain-primary");
        broker.grant("svc-a", tenant_a, BucketOp::ALL);
        broker.grant("svc-b", tenant_b, BucketOp::ALL);

        let req_a = BrokerRequest::new(tenant_a, "svc-a");
        let req_b = BrokerRequest::new(tenant_b, "svc-b");
        let obj_a = ObjectKey::from_locator(&loc_a);
        let obj_b = ObjectKey::from_locator(&loc_b);

        broker
            .put(&req_a, obj_a, payload_a.clone())
            .map_err(|err| TestCaseError::fail(format!("broker.put(a) failed: {err}")))?;
        broker
            .put(&req_b, obj_b, payload_b.clone())
            .map_err(|err| TestCaseError::fail(format!("broker.put(b) failed: {err}")))?;

        let got_a = broker
            .get(&req_a, &obj_a)
            .map_err(|err| TestCaseError::fail(format!("broker.get(a) failed: {err}")))?;
        prop_assert_eq!(got_a, payload_a.clone());

        let head_a = broker
            .head(&req_a, &obj_a)
            .map_err(|err| TestCaseError::fail(format!("broker.head(a) failed: {err}")))?;
        let expected_len = u64::try_from(payload_a.len())
            .map_err(|err| TestCaseError::fail(format!("len conversion failed: {err}")))?;
        prop_assert_eq!(head_a, expected_len);

        // Tenant B cannot read Tenant A's object key in its own namespace.
        prop_assert_eq!(broker.get(&req_b, &obj_a), Err(BrokerError::NotFound));
        prop_assert_eq!(broker.head(&req_b, &obj_a), Err(BrokerError::NotFound));

        let list_a = broker
            .list(&req_a)
            .map_err(|err| TestCaseError::fail(format!("broker.list(a) failed: {err}")))?;
        prop_assert_eq!(list_a, vec![obj_a]);

        // Cross-principal request targeting Tenant A is unauthorized.
        let spoofed = BrokerRequest::new(tenant_a, "svc-b");
        prop_assert_eq!(broker.get(&spoofed, &obj_a), Err(BrokerError::Unauthorized));

        broker
            .delete(&req_a, &obj_a)
            .map_err(|err| TestCaseError::fail(format!("broker.delete(a) failed: {err}")))?;
        prop_assert_eq!(broker.get(&req_a, &obj_a), Err(BrokerError::NotFound));
        // Deleting Tenant A's object leaves Tenant B's object intact.
        let got_b = broker
            .get(&req_b, &obj_b)
            .map_err(|err| TestCaseError::fail(format!("broker.get(b) failed: {err}")))?;
        prop_assert_eq!(got_b, payload_b);
    }

    /// Key rotation advances epoch, invalidates pre-rotation locators with
    /// `ForeignLocator`, preserves owner `Plaintext` while co-tenants see
    /// `CiphertextOnly`, and yields a fresh `ObjectKey::from_locator`.
    #[test]
    fn key_rotation_invalidates_old_locator_and_preserves_visibility_boundary(
        owner in 1_u64..10_000,
        observer_delta in 1_u64..10_000,
        key_v0 in any::<[u8; 32]>(),
        key_v1 in any::<[u8; 32]>(),
        observer_key in any::<[u8; 32]>(),
        content_id in any::<[u8; 32]>(),
        plaintext in proptest::collection::vec(any::<u8>(), 1..192),
    ) {
        prop_assume!(key_v0 != key_v1);
        let observer = owner.saturating_add(observer_delta);

        let mut book = LocatorBook::new();
        book.register_tenant(owner, BucketKey::from_bytes(key_v0));
        book.register_tenant(observer, BucketKey::from_bytes(observer_key));
        prop_assert_eq!(book.key_epoch(owner), Some(0));

        let loc_v0 = book
            .put(owner, content_id, &plaintext)
            .map_err(|err| TestCaseError::fail(format!("book.put failed: {err}")))?;
        prop_assert_eq!(book.resolve(owner, &loc_v0), Ok(content_id));

        let epoch = book
            .rotate_key(owner, BucketKey::from_bytes(key_v1))
            .map_err(|err| TestCaseError::fail(format!("rotate_key failed: {err}")))?;
        prop_assert_eq!(epoch, 1);
        prop_assert_eq!(book.key_epoch(owner), Some(1));

        // Pre-rotation locator is rejected; post-rotation locator resolves.
        prop_assert_eq!(book.resolve(owner, &loc_v0), Err(LocatorError::ForeignLocator));
        let loc_v1 = book
            .locator_for(owner, &content_id)
            .map_err(|err| TestCaseError::fail(format!("locator_for failed: {err}")))?;
        prop_assert_ne!(ObjectKey::from_locator(&loc_v0), ObjectKey::from_locator(&loc_v1));
        prop_assert_eq!(book.resolve(owner, &loc_v1), Ok(content_id));

        // Owner recovers exact plaintext; co-tenant only sees ciphertext bytes.
        let owner_view = book
            .fetch(owner, owner, &content_id)
            .map_err(|err| TestCaseError::fail(format!("owner fetch failed: {err}")))?;
        prop_assert_eq!(owner_view, Fetched::Plaintext(plaintext.clone()));

        let observer_view = book
            .fetch(observer, owner, &content_id)
            .map_err(|err| TestCaseError::fail(format!("observer fetch failed: {err}")))?;
        match observer_view {
            Fetched::CiphertextOnly(cipher) => {
                prop_assert_eq!(cipher.len(), plaintext.len());
            }
            Fetched::Plaintext(_) => {
                return Err(TestCaseError::fail("co-tenant must not receive plaintext"));
            }
        }
    }

    /// `BucketBroker::authorize` fails closed on missing isolation fields,
    /// mismatched trust domain, ungranted operations, and revoked principals.
    #[test]
    fn broker_authorization_fails_closed_across_isolation_domain_and_revoke(
        tenant in 1_u64..100_000,
        principal in "[a-z][a-z0-9_-]{1,16}",
        granted_idx in 0_usize..5,
    ) {
        let mut broker = new_broker("domain-alpha", TrustMode::BrokeredUntrusted)?;

        // Missing tenant or empty/missing principal fails with MissingIsolation.
        let no_tenant = BrokerRequest {
            tenant: None,
            principal: Some(principal.clone()),
        };
        prop_assert_eq!(
            broker.authorize(&no_tenant, BucketOp::Get),
            Err(BrokerError::MissingIsolation("tenant"))
        );

        let empty_principal = BrokerRequest {
            tenant: Some(tenant),
            principal: Some(String::new()),
        };
        prop_assert_eq!(
            broker.authorize(&empty_principal, BucketOp::Get),
            Err(BrokerError::MissingIsolation("principal"))
        );

        // Tenant registered in a different trust domain is rejected even if granted.
        broker.register_tenant(tenant, "domain-beta");
        broker.grant(principal.clone(), tenant, BucketOp::ALL);
        let req = BrokerRequest::new(tenant, principal.clone());
        prop_assert_eq!(broker.authorize(&req, BucketOp::Get), Err(BrokerError::Unauthorized));

        // Re-registering in the broker's domain with a single granted op allows only that op.
        broker.register_tenant(tenant, "domain-alpha");
        broker.revoke(&principal, tenant);
        let allowed_op = BucketOp::ALL[granted_idx];
        broker.grant(principal.clone(), tenant, [allowed_op]);

        for op in BucketOp::ALL {
            if op == allowed_op {
                prop_assert_eq!(broker.authorize(&req, op), Ok(tenant));
            } else {
                prop_assert_eq!(broker.authorize(&req, op), Err(BrokerError::Unauthorized));
            }
        }

        // Revoking removes the granted operation immediately.
        broker.revoke(&principal, tenant);
        prop_assert_eq!(broker.authorize(&req, allowed_op), Err(BrokerError::Unauthorized));
    }

    /// `DedupIndex(StoreKind::SharedBucket)` rejects `DedupScope::Local`,
    /// isolates identical content across tenants, jurisdictions, and `Public`,
    /// and enforces non-empty jurisdiction and present `ScopeSecret`.
    #[test]
    fn dedup_scope_isolation_and_shared_bucket_fail_closed(
        tenant_a_bytes in any::<[u8; 16]>(),
        tenant_b_bytes in any::<[u8; 16]>(),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        content_digest in any::<[u8; 32]>(),
    ) {
        prop_assume!(tenant_a_bytes != tenant_b_bytes);
        prop_assume!(secret_a != secret_b);

        let tenant_a = core_tenant_from_bytes(tenant_a_bytes)?;
        let tenant_b = core_tenant_from_bytes(tenant_b_bytes)?;
        let eu = Jurisdiction("eu".to_owned());
        let us = Jurisdiction("us".to_owned());

        let mut secrets = SecretTable::default();
        secrets.insert(tenant_a.clone(), eu.clone(), ScopeSecret::new(secret_a));
        secrets.insert(tenant_a.clone(), us.clone(), ScopeSecret::new(secret_a));
        secrets.insert(tenant_b.clone(), eu.clone(), ScopeSecret::new(secret_b));

        let scope_a_eu = DedupScope::Tenant {
            tenant: tenant_a.clone(),
            jurisdiction: eu.clone(),
        };
        let scope_a_us = DedupScope::Tenant {
            tenant: tenant_a.clone(),
            jurisdiction: us,
        };
        let scope_b_eu = DedupScope::Tenant {
            tenant: tenant_b,
            jurisdiction: eu,
        };
        let scope_empty_jur = DedupScope::Tenant {
            tenant: tenant_a,
            jurisdiction: Jurisdiction(String::new()),
        };

        // Empty jurisdiction and missing secret fail closed.
        prop_assert_eq!(
            dedup_key(&scope_empty_jur, &content_digest, &secrets),
            Err(DedupError::EmptyJurisdiction)
        );
        let empty_secrets = SecretTable::default();
        prop_assert_eq!(
            dedup_key(&scope_a_eu, &content_digest, &empty_secrets),
            Err(DedupError::MissingScopeSecret)
        );

        let mut shared = DedupIndex::new(StoreKind::SharedBucket);
        prop_assert_eq!(
            shared.admit(&DedupScope::Local, &content_digest, &secrets),
            Err(DedupError::LocalScopeInSharedBucket)
        );

        let k_a_eu = shared
            .admit(&scope_a_eu, &content_digest, &secrets)
            .map_err(|err| TestCaseError::fail(format!("admit a_eu failed: {err}")))?;
        let k_a_us = shared
            .admit(&scope_a_us, &content_digest, &secrets)
            .map_err(|err| TestCaseError::fail(format!("admit a_us failed: {err}")))?;
        let k_b_eu = shared
            .admit(&scope_b_eu, &content_digest, &secrets)
            .map_err(|err| TestCaseError::fail(format!("admit b_eu failed: {err}")))?;
        let k_pub = shared
            .admit(&DedupScope::Public, &content_digest, &secrets)
            .map_err(|err| TestCaseError::fail(format!("admit public failed: {err}")))?;

        // All four scopes produce distinct physical objects for the same content.
        prop_assert!(matches!(k_a_eu, Admitted::Stored(_)), "assertion failed");
        prop_assert!(matches!(k_a_us, Admitted::Stored(_)), "assertion failed");
        prop_assert!(matches!(k_b_eu, Admitted::Stored(_)), "assertion failed");
        prop_assert!(matches!(k_pub, Admitted::Stored(_)), "assertion failed");
        prop_assert_eq!(shared.objects(), 4);
        prop_assert_ne!(k_a_eu.key(), k_a_us.key());
        prop_assert_ne!(k_a_eu.key(), k_b_eu.key());
        prop_assert_ne!(k_a_eu.key(), k_pub.key());
    }

    /// Admitting `count` times in one scope and releasing `count` times
    /// preserves exact reference-count parity, emits `LastReference` only on
    /// the final release, and rejects cross-scope releases with `UnknownObject`.
    #[test]
    fn dedup_index_admit_release_parity_and_cross_scope_rejection(
        tenant_a_bytes in any::<[u8; 16]>(),
        tenant_b_bytes in any::<[u8; 16]>(),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        content_digest in any::<[u8; 32]>(),
        admit_count in 1_u64..12,
    ) {
        prop_assume!(tenant_a_bytes != tenant_b_bytes);
        let tenant_a = core_tenant_from_bytes(tenant_a_bytes)?;
        let tenant_b = core_tenant_from_bytes(tenant_b_bytes)?;
        let jur = Jurisdiction("us".to_owned());

        let mut secrets = SecretTable::default();
        secrets.insert(tenant_a.clone(), jur.clone(), ScopeSecret::new(secret_a));
        secrets.insert(tenant_b.clone(), jur.clone(), ScopeSecret::new(secret_b));

        let scope_a = DedupScope::Tenant {
            tenant: tenant_a,
            jurisdiction: jur.clone(),
        };
        let scope_b = DedupScope::Tenant {
            tenant: tenant_b,
            jurisdiction: jur,
        };

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let first = index
            .admit(&scope_a, &content_digest, &secrets)
            .map_err(|err| TestCaseError::fail(format!("first admit failed: {err}")))?;
        prop_assert!(matches!(first, Admitted::Stored(_)), "assertion failed");
        let key = first.key();

        for expected_refs in 2..=admit_count {
            let next = index
                .admit(&scope_a, &content_digest, &secrets)
                .map_err(|err| TestCaseError::fail(format!("repeat admit failed: {err}")))?;
            prop_assert_eq!(next, Admitted::Deduplicated(key));
            prop_assert_eq!(index.references(&key), expected_refs);
        }

        // Cross-scope release cannot decrement or observe scope A's object.
        prop_assert_eq!(
            index.release(&scope_b, &content_digest, &secrets),
            Err(DedupError::UnknownObject)
        );
        prop_assert_eq!(index.references(&key), admit_count);

        for remaining in (1..admit_count).rev() {
            let released = index
                .release(&scope_a, &content_digest, &secrets)
                .map_err(|err| TestCaseError::fail(format!("release failed: {err}")))?;
            prop_assert_eq!(released, Released::StillReferenced { remaining });
            prop_assert_eq!(index.references(&key), remaining);
        }

        let final_release = index
            .release(&scope_a, &content_digest, &secrets)
            .map_err(|err| TestCaseError::fail(format!("final release failed: {err}")))?;
        prop_assert_eq!(final_release, Released::LastReference { key });
        prop_assert_eq!(index.references(&key), 0);
        prop_assert_eq!(index.objects(), 0);
        prop_assert_eq!(
            index.release(&scope_a, &content_digest, &secrets),
            Err(DedupError::UnknownObject)
        );
    }

    /// `deletion_eligibility` enforces strict fail-closed precedence:
    /// `StillReferenced` > `DeletionDisabled` > `NotLive` > `Eligible`.
    #[test]
    fn deletion_eligibility_fail_closed_precedence(
        tenant_bytes in any::<[u8; 16]>(),
        secret in any::<[u8; 32]>(),
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        fence_proven in any::<bool>(),
        non_reuse_proven in any::<bool>(),
    ) {
        let tenant = core_tenant_from_bytes(tenant_bytes)?;
        let jur = Jurisdiction("eu".to_owned());
        let mut secrets = SecretTable::default();
        secrets.insert(tenant.clone(), jur.clone(), ScopeSecret::new(secret));
        let scope = DedupScope::Tenant {
            tenant,
            jurisdiction: jur,
        };

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let admitted = index
            .admit(&scope, &content_id, &secrets)
            .map_err(|err| TestCaseError::fail(format!("admit failed: {err}")))?;
        let key = admitted.key();

        let canonical = CanonicalId {
            content_id,
            payload_id,
        };

        // 1. While referenced, StillReferenced wins regardless of authority state.
        let bare_authority = GenerationAuthority::new();
        prop_assert_eq!(
            deletion_eligibility(&index, &key, &bare_authority, &canonical),
            DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
        );

        // Release the last reference so refcount == 0.
        let released = index
            .release(&scope, &content_id, &secrets)
            .map_err(|err| TestCaseError::fail(format!("release failed: {err}")))?;
        prop_assert_eq!(released, Released::LastReference { key });

        // 2. With 0 references, partial/missing attestations block with DeletionDisabled
        //    even before checking whether `canonical` is registered/live.
        let mut partial_auth = GenerationAuthority::new();
        if fence_proven {
            partial_auth.attest_fence_proven();
        }
        if non_reuse_proven {
            partial_auth.attest_non_reuse_proven();
        }

        if !(fence_proven && non_reuse_proven) {
            prop_assert_eq!(
                deletion_eligibility(&index, &key, &partial_auth, &canonical),
                DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
            );
        } else {
            // 3. Both attestations proven, but unregistered canonical -> NotLive.
            prop_assert_eq!(
                deletion_eligibility(&index, &key, &partial_auth, &canonical),
                DeletionEligibility::Blocked(DeletionBlock::NotLive)
            );

            // 4. Registering the canonical generation makes it Eligible.
            partial_auth
                .register(canonical)
                .map_err(|err| TestCaseError::fail(format!("authority.register failed: {err}")))?;
            let eligibility = deletion_eligibility(&index, &key, &partial_auth, &canonical);
            prop_assert_eq!(eligibility, DeletionEligibility::Eligible);
            prop_assert!(eligibility.is_eligible(), "assertion failed");
        }
    }
}
