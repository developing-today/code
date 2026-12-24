//! Cross-module property-based tests for `content_store`, `dedup_scope`, and
//! `default_home_store` (Phase 10 Completion, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::content_store::{ContentStoreConfig, DEFAULT_MAX_OBJECT_BYTES};
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, Released, ScopeSecret, SecretTable, StoreKind,
    dedup_key,
};
use id_store::default_home_store::{
    DefaultHomeSnapshot, DefaultHomeStore, DefaultHomeStoreError,
};
use proptest::prelude::*;

fn make_tenant(hex_char: char) -> TenantId {
    TenantId::parse(&hex_char.to_string().repeat(32)).unwrap()
}

fn empty_seed(key_byte: u8) -> DefaultHomeSnapshot {
    DefaultHomeSnapshot {
        qotd_quotes: Vec::new(),
        stream_entries: Vec::new(),
        next_stream_id: 1,
        sessions: Vec::new(),
        next_session_num: 1,
        scoped_hashes: BTreeMap::new(),
        carrier_signing_key_bytes: [key_byte; 32],
        tofu_pins: BTreeMap::new(),
        revoked_caps: BTreeSet::new(),
        recommendation_edges: Vec::new(),
        route_states: BTreeMap::new(),
        journal_seq: 0,
        journal_head_hash: [0u8; 32],
    }
}

proptest! {
    #[test]
    fn dedup_scope_isolates_tenants_and_jurisdictions_and_conserves_refcounts(
        content in any::<[u8; 32]>(),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        admits in 1usize..6,
    ) {
        let tenant_a = make_tenant('a');
        let tenant_b = make_tenant('b');
        let jur_eu = Jurisdiction("eu".to_owned());
        let jur_us = Jurisdiction("us".to_owned());

        let mut secrets = SecretTable::default();
        secrets.insert(tenant_a.clone(), jur_eu.clone(), ScopeSecret::new(secret_a));
        secrets.insert(tenant_b.clone(), jur_eu.clone(), ScopeSecret::new(secret_b));
        secrets.insert(tenant_a.clone(), jur_us.clone(), ScopeSecret::new(secret_a));

        prop_assert_eq!(format!("{:?}", ScopeSecret::new(secret_a)), "ScopeSecret(..)");

        let scope_a_eu = DedupScope::Tenant {
            tenant: tenant_a.clone(),
            jurisdiction: jur_eu.clone(),
        };
        let scope_b_eu = DedupScope::Tenant {
            tenant: tenant_b,
            jurisdiction: jur_eu,
        };
        let scope_a_us = DedupScope::Tenant {
            tenant: tenant_a.clone(),
            jurisdiction: jur_us,
        };
        let scope_empty_jur = DedupScope::Tenant {
            tenant: tenant_a,
            jurisdiction: Jurisdiction(String::new()),
        };

        prop_assert_eq!(
            dedup_key(&scope_empty_jur, &content, &secrets),
            Err(DedupError::EmptyJurisdiction)
        );
        let key_a_eu = dedup_key(&scope_a_eu, &content, &secrets).unwrap();
        let key_b_eu = dedup_key(&scope_b_eu, &content, &secrets).unwrap();
        let key_a_us = dedup_key(&scope_a_us, &content, &secrets).unwrap();
        let key_public = dedup_key(&DedupScope::Public, &content, &secrets).unwrap();
        prop_assert_ne!(key_a_eu, key_b_eu);
        prop_assert_ne!(key_a_eu, key_a_us);
        prop_assert_ne!(key_a_eu, key_public);

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        prop_assert_eq!(
            index.admit(&DedupScope::Local, &content, &secrets),
            Err(DedupError::LocalScopeInSharedBucket)
        );
        for i in 0..admits {
            let res = index.admit(&scope_a_eu, &content, &secrets).unwrap();
            if i == 0 {
                prop_assert_eq!(res, Admitted::Stored(key_a_eu));
            } else {
                prop_assert_eq!(res, Admitted::Deduplicated(key_a_eu));
            }
        }
        prop_assert_eq!(index.references(&key_a_eu), admits as u64);
        prop_assert_eq!(index.objects(), 1);
        prop_assert_eq!(
            index.release(&scope_b_eu, &content, &secrets),
            Err(DedupError::UnknownObject)
        );
        for i in (0..admits).rev() {
            let rel = index.release(&scope_a_eu, &content, &secrets).unwrap();
            if i == 0 {
                prop_assert_eq!(rel, Released::Unreferenced(key_a_eu));
            } else {
                prop_assert_eq!(rel, Released::Retained { remaining: i as u64 });
            }
        }
        prop_assert_eq!(index.references(&key_a_eu), 0);
        prop_assert_eq!(index.objects(), 0);
    }

    #[test]
    fn content_store_default_config_matches_ceiling(
        custom_cap in 1u64..=DEFAULT_MAX_OBJECT_BYTES,
    ) {
        let cfg = ContentStoreConfig::default();
        prop_assert_eq!(cfg.max_object_bytes, DEFAULT_MAX_OBJECT_BYTES);
        let custom = ContentStoreConfig {
            max_object_bytes: custom_cap,
            ..cfg
        };
        prop_assert_eq!(custom.max_object_bytes, custom_cap);
    }

    #[test]
    fn default_home_store_in_memory_roundtrips_qotd_scoped_hashes_and_routes(
        key_byte in 1u8..=254,
        author in "[a-zA-Z0-9 _-]{1,32}",
        quote_text in "[a-zA-Z0-9 ,.!?]{1,96}",
        scope_id in "[a-z0-9_-]{1,24}",
        alias in "[a-z0-9_.-]{1,24}",
        payload_v1 in "[a-zA-Z0-9 ]{1,64}",
        payload_v2 in "[a-zA-Z0-9 ]{1,64}",
        route_ns in "[a-z0-9/._-]{1,32}",
        route_bytes in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let store = DefaultHomeStore::in_memory(None).unwrap();
        let snap1 = store.load_or_seed(empty_seed(key_byte)).unwrap();
        let snap2 = store.load_or_seed(empty_seed(key_byte.wrapping_add(1))).unwrap();
        prop_assert_eq!(snap1.carrier_signing_key_bytes, snap2.carrier_signing_key_bytes);

        let q1 = store.add_qotd(author.clone(), quote_text.clone()).unwrap();
        let q2 = store.add_qotd(author, quote_text).unwrap();
        prop_assert_eq!(q1.id, "q-1");
        prop_assert_eq!(q2.id, "q-2");

        let (h1, rec1) = store.put_scoped_hash(&scope_id, &alias, &payload_v1).unwrap();
        let (h2, rec2) = store.put_scoped_hash(&scope_id, &alias, &payload_v2).unwrap();
        prop_assert_eq!(rec1.scope_id, scope_id.clone());
        prop_assert_eq!(rec2.alias, alias);
        prop_assert_eq!(h1, hex::encode(blake3::hash(payload_v1.as_bytes()).as_bytes()));
        prop_assert_eq!(h2, hex::encode(blake3::hash(payload_v2.as_bytes()).as_bytes()));

        prop_assert!(matches!(
            store.save_route_state("   ", &route_bytes),
            Err(DefaultHomeStoreError::CorruptMeta(_))
        ));
        store.save_route_state(&route_ns, &route_bytes).unwrap();
        prop_assert_eq!(
            store.load_route_state(&route_ns).unwrap(),
            Some(route_bytes)
        );
        prop_assert!(store.delete_route_state(&route_ns).unwrap());
        prop_assert!(!store.delete_route_state(&route_ns).unwrap());
        prop_assert_eq!(store.load_route_state(&route_ns).unwrap(), None);

        let verified_seq = store.verify_journal().unwrap();
        prop_assert!(verified_seq >= 5);
    }
}
