//! Phase 14 cross-module property-based integration tests for `vfs_snapshot`,
//! `vfs_turso_store`, `sidecar_migration`, `migration_record`, and
//! `dedup_scope` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::collections::BTreeMap;

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupIndex, DedupScope, ScopeSecret, SecretTable, StoreKind,
};
use id_store::migration_record::{SourceReference, digest_hex};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, legacy_source_digest,
    parse_legacy,
};
use id_store::turso::{PipelineTransport, TursoError};
use id_store::vfs_manifest::EpochKey;
use id_store::vfs_projector::StoreError;
use id_store::vfs_snapshot::{OrphanClass, orphan_scan, read_snapshot, snapshot_digest};
use id_store::vfs_turso_store::TursoStore;
use proptest::prelude::*;

#[derive(Debug)]
struct OfflineTransport;

impl PipelineTransport for OfflineTransport {
    fn pipeline(&self, _body: &[u8]) -> Result<Vec<u8>, TursoError> {
        Err(TursoError::Transport(String::from("offline-p14")))
    }
}

fn tenant_id(ch: char) -> TenantId {
    TenantId::parse(&ch.to_string().repeat(32)).unwrap()
}

fn arb_legacy_tag() -> impl Strategy<Value = LegacyMetaTag> {
    (
        "[a-z][a-z0-9_-]{0,12}",
        prop::option::of("[a-zA-Z0-9 _.-]{0,24}"),
        prop_oneof![
            Just(None),
            "[0-9a-f]{8,24}".prop_map(|h| Some(LegacyMetaLink::Hash(h))),
            "[a-zA-Z0-9._/-]{1,20}".prop_map(|n| Some(LegacyMetaLink::Name(n))),
        ],
        0u64..1_000_000u64,
        0u64..1_000_000u64,
    )
        .prop_map(|(key, value, link, created_at, delta)| LegacyMetaTag {
            subject: String::from("doc-p14"),
            key,
            value,
            link,
            created_at,
            modified_at: created_at.saturating_add(delta),
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `vfs_snapshot` digest determinism, `OrphanClass` tokens, empty scan,
    /// non-Parquet rejection, and `TursoStore::open` offline propagation.
    #[test]
    fn prop_vfs_snapshot_and_turso_store_invariants(
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        epoch in 1u64..10_000u64,
        workspace in "[a-z0-9_-]{1,16}",
        tenant in "[a-z0-9:_-]{1,16}",
    ) {
        let d1 = snapshot_digest(&payload);
        let d2 = snapshot_digest(&payload);
        prop_assert_eq!(&d1, &d2);
        prop_assert!(!d1.is_empty());

        let mut flipped = payload.clone();
        flipped[0] ^= 0xFF;
        prop_assert_ne!(snapshot_digest(&flipped), d1);

        prop_assert_eq!(OrphanClass::AllDeleted.token(), "all-deleted");
        prop_assert_eq!(OrphanClass::NoFresh.token(), "no-fresh");
        prop_assert!(orphan_scan(&[], &workspace, &tenant, &EpochKey::snapshot(epoch)).is_empty());

        // Random payloads without Parquet magic header must fail cleanly.
        if !payload.starts_with(b"PAR1") {
            prop_assert!(read_snapshot(&payload).is_err());
        }

        let err = TursoStore::open(OfflineTransport, &workspace, &tenant).unwrap_err();
        prop_assert_eq!(err, StoreError::Unavailable);
    }

    /// `sidecar_migration` double-read/attested equivalence and
    /// `migration_record` digest + denied-source redaction invariants.
    #[test]
    fn prop_sidecar_migration_and_migration_record_redaction(
        version in any::<u32>(),
        tags in prop::collection::vec(arb_legacy_tag(), 0..=6),
        source_id in "[a-z0-9_.-]{1,24}",
        secret_title in "[a-zA-Z0-9 _-]{1,24}",
        secret_val in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let doc = LegacyMetaDoc { version, tags };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let parsed = parse_legacy(&bytes).unwrap();
        prop_assert_eq!(&parsed, &doc);

        let src_digest = legacy_source_digest(&bytes);
        let double_read = LegacySourceView::from_double_read(&bytes, &bytes).unwrap();
        let attested = LegacySourceView::attested(&bytes, &src_digest).unwrap();
        prop_assert_eq!(&double_read, &attested);
        prop_assert_eq!(double_read.doc(), &doc);
        prop_assert_eq!(double_read.source_digest(), src_digest);

        let hex_digest = digest_hex(&bytes);
        prop_assert_eq!(hex_digest.len(), 64);
        { let __pa = hex_digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')); prop_assert!(__pa); };

        let mut private_fields = BTreeMap::new();
        private_fields.insert(String::from("secret_note"), secret_val);
        let denied_ref = SourceReference {
            source_id: source_id.clone(),
            authorized: false,
            title: Some(secret_title),
            private_fields,
        };
        let redacted = denied_ref.reader_view();
        prop_assert_eq!(redacted.source_id, source_id);
        prop_assert_eq!(redacted.title, None);
        prop_assert!(redacted.private_fields.is_empty());
    }

    /// `DedupIndex` must isolate identical content across tenants,
    /// jurisdictions, and public scope while deduplicating within a scope.
    #[test]
    fn prop_dedup_scope_cross_tenant_isolation(
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        secret_a_eu in any::<[u8; 32]>(),
        secret_a_us in any::<[u8; 32]>(),
        secret_b_eu in any::<[u8; 32]>(),
    ) {
        let content_hash = *blake3::hash(&payload).as_bytes();
        let eu = Jurisdiction(String::from("eu"));
        let us = Jurisdiction(String::from("us"));

        let mut secrets = SecretTable::default();
        secrets.insert(tenant_id('a'), eu.clone(), ScopeSecret::new(secret_a_eu));
        secrets.insert(tenant_id('a'), us.clone(), ScopeSecret::new(secret_a_us));
        secrets.insert(tenant_id('b'), eu.clone(), ScopeSecret::new(secret_b_eu));

        let scope_a_eu = DedupScope::Tenant {
            tenant: tenant_id('a'),
            jurisdiction: eu.clone(),
        };
        let scope_a_us = DedupScope::Tenant {
            tenant: tenant_id('a'),
            jurisdiction: us,
        };
        let scope_b_eu = DedupScope::Tenant {
            tenant: tenant_id('b'),
            jurisdiction: eu,
        };

        let mut idx = DedupIndex::new(StoreKind::SharedBucket);
        let first = idx.admit(&scope_a_eu, &content_hash, &secrets).unwrap();
        { let __pa = matches!(first, Admitted::Stored(_)); prop_assert!(__pa); };
        let second = idx.admit(&scope_a_eu, &content_hash, &secrets).unwrap();
        prop_assert_eq!(second, Admitted::Deduplicated(first.key()));
        prop_assert_eq!(idx.references(&first.key()), 2);

        for other in [scope_a_us, scope_b_eu, DedupScope::Public] {
            let admitted = idx.admit(&other, &content_hash, &secrets).unwrap();
            { let __pa = matches!(admitted, Admitted::Stored(_)); prop_assert!(__pa); };
            prop_assert_ne!(admitted.key(), first.key());
        }
    }
}
