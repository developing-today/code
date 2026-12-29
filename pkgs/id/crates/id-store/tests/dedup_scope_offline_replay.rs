#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Defensive offline-replay verification tests for `id_store::dedup_scope` (Refs #21506).

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, DeletionBlock, DeletionEligibility, Released,
    ScopeSecret, SecretTable, StoreKind, dedup_key, deletion_eligibility,
};
use id_store::reference_generation::{CanonicalId, GenerationAuthority};

fn tenant(ch: char) -> TenantId {
    TenantId::parse(&ch.to_string().repeat(32)).unwrap()
}

fn jurisdiction(code: &str) -> Jurisdiction {
    Jurisdiction(code.to_owned())
}

fn digest(label: &str) -> [u8; 32] {
    *blake3::hash(label.as_bytes()).as_bytes()
}

fn canonical(content_id: [u8; 32]) -> CanonicalId {
    CanonicalId {
        content_id,
        payload_id: [0x33; 32],
    }
}

fn proven_authority(content_id: [u8; 32]) -> GenerationAuthority {
    let mut auth = GenerationAuthority::new();
    auth.register(canonical(content_id)).unwrap();
    auth.attest_fence_proven();
    auth.attest_non_reuse_proven();
    auth
}

#[test]
fn domain_separation_prevents_cross_scope_oracle_and_redacts_secret_debug() {
    let secret = ScopeSecret::new([0x7a; 32]);
    assert_eq!(format!("{secret:?}"), "ScopeSecret(..)");

    // Even if two tenants or jurisdictions share identical secret bytes, length-prefixed domain
    // framing must still produce distinct physical deduplication keys.
    let mut table = SecretTable::default();
    table.insert(tenant('a'), jurisdiction("eu"), secret.clone());
    table.insert(tenant('b'), jurisdiction("eu"), secret.clone());
    table.insert(tenant('a'), jurisdiction("us"), secret);

    let blob = digest("same-plaintext-blob");
    let k_local = dedup_key(&DedupScope::Local, &blob, &table).unwrap();
    let k_public = dedup_key(&DedupScope::Public, &blob, &table).unwrap();
    let k_a_eu = dedup_key(
        &DedupScope::Tenant {
            tenant: tenant('a'),
            jurisdiction: jurisdiction("eu"),
        },
        &blob,
        &table,
    )
    .unwrap();
    let k_b_eu = dedup_key(
        &DedupScope::Tenant {
            tenant: tenant('b'),
            jurisdiction: jurisdiction("eu"),
        },
        &blob,
        &table,
    )
    .unwrap();
    let k_a_us = dedup_key(
        &DedupScope::Tenant {
            tenant: tenant('a'),
            jurisdiction: jurisdiction("us"),
        },
        &blob,
        &table,
    )
    .unwrap();

    let all = [k_local, k_public, k_a_eu, k_b_eu, k_a_us];
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            assert_ne!(all[i], all[j], "scope keys {i} and {j} must not collide");
        }
    }
}

#[test]
fn shared_bucket_refuses_local_scope_empty_jurisdiction_and_missing_secret() {
    let mut table = SecretTable::default();
    table.insert(tenant('a'), jurisdiction("eu"), ScopeSecret::new([1; 32]));
    let mut index = DedupIndex::new(StoreKind::SharedBucket);
    let blob = digest("gated-blob");

    assert_eq!(
        index.admit(&DedupScope::Local, &blob, &table),
        Err(DedupError::LocalScopeInSharedBucket)
    );
    assert_eq!(
        index.release(&DedupScope::Local, &blob, &table),
        Err(DedupError::LocalScopeInSharedBucket)
    );

    let empty_jur = DedupScope::Tenant {
        tenant: tenant('a'),
        jurisdiction: jurisdiction(""),
    };
    assert_eq!(
        index.admit(&empty_jur, &blob, &table),
        Err(DedupError::EmptyJurisdiction)
    );

    let missing_secret = DedupScope::Tenant {
        tenant: tenant('b'),
        jurisdiction: jurisdiction("eu"),
    };
    assert_eq!(
        index.admit(&missing_secret, &blob, &table),
        Err(DedupError::MissingScopeSecret)
    );

    assert!(index.is_empty());
    assert_eq!(index.total_references(), 0);
}

#[test]
fn admit_and_release_preserve_cross_scope_isolation_on_replayed_uploads() {
    let mut table = SecretTable::default();
    table.insert(tenant('a'), jurisdiction("eu"), ScopeSecret::new([2; 32]));
    table.insert(tenant('b'), jurisdiction("eu"), ScopeSecret::new([3; 32]));

    let scope_a = DedupScope::Tenant {
        tenant: tenant('a'),
        jurisdiction: jurisdiction("eu"),
    };
    let scope_b = DedupScope::Tenant {
        tenant: tenant('b'),
        jurisdiction: jurisdiction("eu"),
    };
    let blob = digest("replayed-blob");

    let mut index = DedupIndex::new(StoreKind::SharedBucket);
    let a1 = index.admit(&scope_a, &blob, &table).unwrap();
    let b1 = index.admit(&scope_b, &blob, &table).unwrap();
    let p1 = index.admit(&DedupScope::Public, &blob, &table).unwrap();

    // Every distinct scope must observe Stored (never revealing another scope's upload).
    assert!(matches!(a1, Admitted::Stored(_)));
    assert!(matches!(b1, Admitted::Stored(_)));
    assert!(matches!(p1, Admitted::Stored(_)));
    assert_eq!(index.objects(), 3);

    // Replay inside scope_a deduplicates only against scope_a.
    let a2 = index.admit(&scope_a, &blob, &table).unwrap();
    assert_eq!(a2, Admitted::Deduplicated(a1.key()));
    assert_eq!(index.references(&a1.key()), 2);
    assert_eq!(index.references(&b1.key()), 1);

    // Releasing scope_b frees only scope_b and rejects double-release.
    assert_eq!(
        index.release(&scope_b, &blob, &table).unwrap(),
        Released::LastReference { key: b1.key() }
    );
    assert_eq!(
        index.release(&scope_b, &blob, &table),
        Err(DedupError::UnknownObject)
    );
    assert_eq!(index.references(&a1.key()), 2);
    assert_eq!(index.references(&p1.key()), 1);
}

#[test]
fn local_single_user_store_allows_local_scope_without_secrets_and_isolates_public() {
    let empty_secrets = SecretTable::default();
    let mut index = DedupIndex::new(StoreKind::LocalSingleUser);
    let blob = digest("single-user-blob");

    let local_1 = index
        .admit(&DedupScope::Local, &blob, &empty_secrets)
        .unwrap();
    let local_2 = index
        .admit(&DedupScope::Local, &blob, &empty_secrets)
        .unwrap();
    let pub_1 = index
        .admit(&DedupScope::Public, &blob, &empty_secrets)
        .unwrap();

    assert!(local_1.is_stored());
    assert!(local_2.is_deduplicated());
    assert!(pub_1.is_stored());
    assert_ne!(local_1.key(), pub_1.key());
    assert_eq!(index.objects(), 2);
    assert_eq!(index.total_references(), 3);
}

#[test]
fn deletion_eligibility_enforces_strict_fail_closed_precedence_and_post_fence_not_live() {
    let mut table = SecretTable::default();
    let scope_a = DedupScope::Tenant {
        tenant: tenant('a'),
        jurisdiction: jurisdiction("eu"),
    };
    table.insert(tenant('a'), jurisdiction("eu"), ScopeSecret::new([4; 32]));
    let blob = digest("precedence-blob");

    let mut index = DedupIndex::new(StoreKind::SharedBucket);
    let admitted = index.admit(&scope_a, &blob, &table).unwrap();

    // 1. Referenced + unproven authority + unknown canonical => StillReferenced wins.
    let empty_unproven = GenerationAuthority::new();
    assert_eq!(
        deletion_eligibility(&index, &admitted.key(), &empty_unproven, &canonical(blob)),
        DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
    );

    // Release final reference.
    index.release(&scope_a, &blob, &table).unwrap();

    // 2. Partial attestation (fence only, non-reuse missing) => DeletionDisabled.
    let mut half_proven = GenerationAuthority::new();
    half_proven.register(canonical(blob)).unwrap();
    half_proven.attest_fence_proven();
    assert_eq!(
        deletion_eligibility(&index, &admitted.key(), &half_proven, &canonical(blob)),
        DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
    );

    // 3. Proven authority, unknown canonical => NotLive.
    let proven_other = proven_authority(digest("other-blob"));
    assert_eq!(
        deletion_eligibility(&index, &admitted.key(), &proven_other, &canonical(blob)),
        DeletionEligibility::Blocked(DeletionBlock::NotLive)
    );

    // 4. Proven authority + live canonical => Eligible; after fencing => NotLive.
    let mut auth = proven_authority(blob);
    assert_eq!(
        deletion_eligibility(&index, &admitted.key(), &auth, &canonical(blob)),
        DeletionEligibility::Eligible
    );
    auth.fence_tombstone(&canonical(blob), 100).unwrap();
    assert_eq!(
        deletion_eligibility(&index, &admitted.key(), &auth, &canonical(blob)),
        DeletionEligibility::Blocked(DeletionBlock::NotLive)
    );
}

#[test]
fn re_admission_after_last_reference_flips_eligibility_back_to_blocked() {
    let mut table = SecretTable::default();
    let scope_a = DedupScope::Tenant {
        tenant: tenant('a'),
        jurisdiction: jurisdiction("eu"),
    };
    table.insert(tenant('a'), jurisdiction("eu"), ScopeSecret::new([5; 32]));
    let blob = digest("re-admit-race-blob");

    let mut index = DedupIndex::new(StoreKind::SharedBucket);
    let first = index.admit(&scope_a, &blob, &table).unwrap();
    index.release(&scope_a, &blob, &table).unwrap();

    let mut auth = proven_authority(blob);
    assert!(deletion_eligibility(&index, &first.key(), &auth, &canonical(blob)).is_eligible());

    // Replayed upload re-admits the same blob under the same scope: eligibility must block again.
    let re_admitted = index.admit(&scope_a, &blob, &table).unwrap();
    assert_eq!(re_admitted, Admitted::Stored(first.key()));
    assert_eq!(
        deletion_eligibility(&index, &first.key(), &auth, &canonical(blob)),
        DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
    );

    // Even if released again, an active upload-intent lease still blocks tombstone fencing.
    index.release(&scope_a, &blob, &table).unwrap();
    auth.acquire_lease(&canonical(blob), [9; 32], 500).unwrap();
    assert!(auth.fence_tombstone(&canonical(blob), 499).is_err());
    assert!(auth.fence_tombstone(&canonical(blob), 500).is_ok());
}
