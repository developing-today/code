//! Cross-module property-based integration tests covering
//! `instance_persistence::store`, `gc`, and `turso`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;

use id_core::game_persistence::InstancePersistencePolicy;
use id_store::gc::{
    Budget, Candidate, CandidateState, CollectionBasis, CollectionManifest, CollectorMode,
    KeepReason, MANIFEST_SCHEMA, MemoryObjectStore, ObjectStore, StoreFault,
};
use id_store::instance_persistence::GamePersistenceStore;
use id_store::reference_generation::{CanonicalId, GenerationAuthority, PhysicalKey};
use id_store::turso::{
    HttpTransport, STORE_TABLES, SqlValue, Statement, TENANT_STORE_FORMAT, TursoError,
};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn instance_persistence_store_create_list_delete_and_epoch_zero_rejection(
        inst_id in "inst-[a-z0-9]{3,12}",
        app_id in "app-[a-z0-9]{3,10}",
        world_id in "world-[a-z0-9]{3,10}",
        epoch in 1u64..1000,
        now_ms in 1_000u64..1_000_000,
    ) {
        let store = GamePersistenceStore::in_memory().unwrap();

        // Zero write_lease_epoch must be rejected fail-closed.
        prop_assert!(store
            .create_instance(
                inst_id.clone(),
                app_id.clone(),
                world_id.clone(),
                InstancePersistencePolicy::Ephemeral { session_lease_ttl_ms: 10_000, grace_after_close_ms: 5_000 },
                0,
                now_ms,
            )
            .is_err(), "assertion failed");

        // Blank identifier must be rejected fail-closed.
        prop_assert!(store
            .create_instance(
                "",
                app_id.clone(),
                world_id.clone(),
                InstancePersistencePolicy::Ephemeral { session_lease_ttl_ms: 10_000, grace_after_close_ms: 5_000 },
                epoch,
                now_ms,
            )
            .is_err(), "assertion failed");

        // Valid creation persists and is retrievable via get_instance and list_instances.
        let rec = store
            .create_instance(
                inst_id.clone(),
                app_id.clone(),
                world_id.clone(),
                InstancePersistencePolicy::Ephemeral { session_lease_ttl_ms: 10_000, grace_after_close_ms: 5_000 },
                epoch,
                now_ms,
            )
            .unwrap();
        prop_assert_eq!(&rec.instance_id, &inst_id);
        prop_assert_eq!(rec.write_lease_epoch, epoch);
        prop_assert_eq!(rec.latest_autosave_seq, 0);

        let fetched = store.get_instance(&inst_id).unwrap().unwrap();
        prop_assert_eq!(fetched, rec);
        prop_assert_eq!(store.list_instances().unwrap().len(), 1);

        // Duplicate instance_id is rejected.
        prop_assert!(store
            .create_instance(
                inst_id.clone(),
                app_id,
                world_id,
                InstancePersistencePolicy::Ephemeral { session_lease_ttl_ms: 10_000, grace_after_close_ms: 5_000 },
                epoch,
                now_ms + 1,
            )
            .is_err(), "assertion failed");

        // Fresh instance with no autosaves can be deleted cleanly.
        prop_assert!(store.delete_fresh_instance(&inst_id).unwrap());
        prop_assert!(store.get_instance(&inst_id).unwrap().is_none());
        prop_assert!(store.list_instances().unwrap().is_empty());
    }

    #[test]
    fn gc_manifest_planning_fault_retry_and_no_delete_invariants(
        key_bytes in prop::array::uniform32(any::<u8>()),
        obj_size in 64u64..1_000_000,
        grace_ticks in 1u64..50,
        fail_count in 0usize..3,
    ) {
        prop_assert_eq!(MANIFEST_SCHEMA, "id/gc-manifest/v1");

        let cid = CanonicalId { content_id: key_bytes, payload_id: key_bytes };
        let pkey = PhysicalKey { content_id: cid.content_id, generation: 1 };

        // MemoryObjectStore fault injection is retryable and preserves stored bytes until delete succeeds.
        let mut mem_store = MemoryObjectStore::new();
        mem_store.put(pkey, obj_size);
        prop_assert!(mem_store.contains(&pkey));
        prop_assert_eq!(mem_store.stored_bytes(), obj_size);

        mem_store.fail_next_deletes(fail_count);
        for _ in 0..fail_count {
            prop_assert_eq!(mem_store.delete(&pkey), Err(StoreFault::Unavailable));
            prop_assert!(mem_store.contains(&pkey));
        }
        prop_assert!(mem_store.delete(&pkey).is_ok());
        prop_assert!(!mem_store.contains(&pkey));
        prop_assert_eq!(mem_store.stored_bytes(), 0);
        prop_assert_eq!(mem_store.deletes_issued(), &[pkey]);

        // Planning against an empty GenerationAuthority marks unknown candidates as Kept(Unknown).
        let mut authority = GenerationAuthority::new();
        let candidates = [Candidate {
            content: cid,
            bytes: obj_size,
            basis: CollectionBasis::Unreferenced,
        }];
        let mut manifest = CollectionManifest::plan(&authority, &candidates, grace_ticks);
        prop_assert_eq!(manifest.entries.len(), 1);
        prop_assert_eq!(manifest.entries[0].state, CandidateState::Kept(KeepReason::Unknown));
        prop_assert!(manifest.is_complete());

        let report = manifest.step(&mut authority, &mut mem_store, 100, Budget { objects: 100, bytes: 1_000_000 });
        if manifest.mode == CollectorMode::NoDelete {
            prop_assert_eq!(report.reclaimed_bytes.values().copied().sum::<u64>(), 0);
        }
    }

    #[test]
    fn turso_http_transport_url_validation_and_statement_invariants(
        host in "[a-z]{3,12}\\.turso\\.io",
        token in "[a-zA-Z0-9._-]{8,32}",
        sql_text in "[a-zA-Z0-9_ ]{4,32}",
        int_arg in any::<i64>(),
    ) {
        prop_assert_eq!(TENANT_STORE_FORMAT, "id.tenant.store.v1");
        prop_assert!(!STORE_TABLES.is_empty());

        // The constructor accepts HTTPS, libsql and local HTTP. A remote
        // plaintext endpoint and an empty address are refused before use.
        for url in [format!("https://{host}"), format!("libsql://{host}"), "http://localhost".to_owned()] {
            prop_assert!(HttpTransport::new(&url, token.clone()).is_ok());
        }
        let remote = format!("http://{host}");
        prop_assert!(matches!(
            HttpTransport::new(&remote, token.clone()),
            Err(TursoError::Transport(reason)) if reason.contains("only allowed for loopback")
        ));
        prop_assert!(matches!(
            HttpTransport::new("", token),
            Err(TursoError::Transport(reason)) if reason.contains("empty")
        ));

        // Statement construction preserves SQL and typed arguments.
        let stmt = Statement::with_args(
            sql_text.clone(),
            vec![SqlValue::Integer(int_arg), SqlValue::Null],
        );
        prop_assert_eq!(stmt.sql, sql_text);
        prop_assert_eq!(stmt.args.len(), 2);
    }
}
