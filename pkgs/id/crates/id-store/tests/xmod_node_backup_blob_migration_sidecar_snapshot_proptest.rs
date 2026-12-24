//! Cross-module property-based integration tests spanning `node_backup`
//! (`archive`, `compact`), `blob_migration` (`BlobMigrationStore`), and
//! `sidecar_snapshot` (`SidecarBodyV1`, `SidecarEnvelopeV1`, `SidecarHeadV1`).

use std::collections::BTreeMap;
use std::fs;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::graph::blob_migration::MigrationPlanId;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::blob_migration::{
    BlobMigrationStore, BlobMigrationStoreError, MAX_ABORT_REASON_BYTES,
};
use id_store::blob_object_store::BlobObjectStore;
use id_store::node_backup::{
    NodeBackupOptions, NodeRestoreOptions, compact_node_redb_stores, create_node_backup,
    restore_node_backup, verify_node_backup,
};
use id_store::sidecar_snapshot::{
    HEAD_FILE_NAME, MAX_LABEL_BYTES, SidecarBodyV1, SidecarEnvelopeV1, SidecarHeadV1, decode_view,
    encode_view, snapshot_file_name,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn label_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-zA-Z0-9._:/-]{1,48}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("default-label".to_owned()).boxed())
}

fn view_map_strategy() -> BoxedStrategy<BTreeMap<String, Value>> {
    prop::collection::btree_map(label_strategy(), label_strategy(), 0..8)
        .prop_map(|entries| {
            entries
                .into_iter()
                .map(|(k, v)| (k, Value::Text(v)))
                .collect()
        })
        .boxed()
}

fn build_signed_sidecar_pair(
    seed: [u8; 32],
    subject_bytes: &[u8],
    namespace_id: &str,
    tenant_scope: &str,
    domain_context: &str,
    signer_id: &str,
    created_at: u64,
    view: &BTreeMap<String, Value>,
) -> Result<(SidecarEnvelopeV1, SidecarHeadV1), String> {
    let key = SigningKey::from_bytes(&seed);
    let subject_id = ContentId::of_bytes(HashProfile::RawBlake3_256, subject_bytes)
        .map_err(|e| format!("ContentId::of_bytes failed: {e:?}"))?;
    let payload = encode_view(view).map_err(|e| format!("encode_view failed: {e:?}"))?;
    let body = SidecarBodyV1::for_payload(
        subject_id,
        namespace_id.to_owned(),
        tenant_scope.to_owned(),
        0,
        None,
        created_at,
        domain_context.to_owned(),
        signer_id.to_owned(),
        key.verifying_key().to_bytes(),
        HashProfile::RawBlake3_256,
        &payload,
    )
    .map_err(|e| format!("SidecarBodyV1::for_payload failed: {e:?}"))?;
    let env = SidecarEnvelopeV1::sign(body, payload, &key)
        .map_err(|e| format!("SidecarEnvelopeV1::sign failed: {e:?}"))?;
    let head = SidecarHeadV1::genesis(&env, &key)
        .map_err(|e| format!("SidecarHeadV1::genesis failed: {e:?}"))?;
    Ok((env, head))
}

proptest! {
    /// Verifies that `SidecarEnvelopeV1` and `SidecarHeadV1` genesis + advance
    /// chains round-trip losslessly through canonical CBOR and pass signature
    /// verification.
    #[test]
    fn prop_sidecar_view_envelope_head_genesis_and_advance_roundtrip(
        seed in any::<[u8; 32]>(),
        subject_bytes in prop::collection::vec(any::<u8>(), 1..128),
        namespace_id in label_strategy(),
        tenant_scope in label_strategy(),
        domain_context in label_strategy(),
        signer_id in label_strategy(),
        created_at in 1u64..1_000_000_000u64,
        view0 in view_map_strategy(),
        view1 in view_map_strategy(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok((env0, head0)) = build_signed_sidecar_pair(
            seed,
            &subject_bytes,
            &namespace_id,
            &tenant_scope,
            &domain_context,
            &signer_id,
            created_at,
            &view0,
        ) else {
            return Err(TestCaseError::fail("failed to build genesis sidecar pair"));
        };

        let dispatch = ProfileDispatch::default();
        prop_assert!(env0.verify(&dispatch).is_ok(), "assertion failed");
        prop_assert!(head0.verify().is_ok(), "assertion failed");

        let Ok(env0_bytes) = env0.canonical_bytes() else {
            return Err(TestCaseError::fail("env0.canonical_bytes failed"));
        };
        let Ok(env0_dec) = SidecarEnvelopeV1::decode(&env0_bytes) else {
            return Err(TestCaseError::fail("SidecarEnvelopeV1::decode failed"));
        };
        prop_assert_eq!(&env0_dec, &env0);
        let Ok(dec_view0) = env0_dec.view() else {
            return Err(TestCaseError::fail("env0_dec.view failed"));
        };
        prop_assert_eq!(&dec_view0, &view0);
        let Ok(direct_view0) = decode_view(&env0_dec.raw_payload_bytes) else {
            return Err(TestCaseError::fail("decode_view failed"));
        };
        prop_assert_eq!(direct_view0, view0);

        let Ok(snap0_id) = env0.snapshot_id() else {
            return Err(TestCaseError::fail("env0.snapshot_id failed"));
        };
        let Ok(payload1) = encode_view(&view1) else {
            return Err(TestCaseError::fail("encode_view(view1) failed"));
        };
        let Ok(body1) = SidecarBodyV1::for_payload(
            env0.body.subject_content_id,
            namespace_id,
            tenant_scope,
            1,
            Some(snap0_id),
            created_at.saturating_add(1),
            domain_context,
            signer_id,
            key.verifying_key().to_bytes(),
            HashProfile::RawBlake3_256,
            &payload1,
        ) else {
            return Err(TestCaseError::fail("SidecarBodyV1::for_payload gen 1 failed"));
        };
        let Ok(env1) = SidecarEnvelopeV1::sign(body1, payload1, &key) else {
            return Err(TestCaseError::fail("SidecarEnvelopeV1::sign gen 1 failed"));
        };
        let Ok(head1) = head0.advance(&env0, &env1, &key) else {
            return Err(TestCaseError::fail("SidecarHeadV1::advance failed"));
        };
        prop_assert_eq!(head1.generation, 1);
        prop_assert!(head1.verify().is_ok(), "assertion failed");

        let Ok(head1_bytes) = head1.canonical_bytes() else {
            return Err(TestCaseError::fail("head1.canonical_bytes failed"));
        };
        let Ok(head1_dec) = SidecarHeadV1::decode(&head1_bytes) else {
            return Err(TestCaseError::fail("SidecarHeadV1::decode failed"));
        };
        prop_assert_eq!(head1_dec, head1);
    }

    /// Verifies that `SidecarBodyV1` rejects oversize (`> MAX_LABEL_BYTES`) labels
    /// and that single-byte tampering of canonical `SidecarEnvelopeV1` or
    /// `SidecarHeadV1` bytes is rejected by decode or verification.
    #[test]
    fn prop_sidecar_snapshot_rejects_oversize_labels_and_tampered_bytes(
        seed in any::<[u8; 32]>(),
        subject_bytes in prop::collection::vec(any::<u8>(), 1..64),
        extra_label in 1usize..32usize,
        flip_idx in 0usize..512usize,
        view in view_map_strategy(),
    ) {
        let Ok((env, head)) = build_signed_sidecar_pair(
            seed,
            &subject_bytes,
            "ns-main",
            "tenant-a",
            "ctx-prod",
            "signer-1",
            42,
            &view,
        ) else {
            return Err(TestCaseError::fail("failed to build baseline sidecar pair"));
        };

        // Oversize label must fail canonical serialization.
        let mut bad_body = env.body.clone();
        bad_body.namespace_id = "n".repeat(MAX_LABEL_BYTES + extra_label);
        prop_assert!(bad_body.canonical_bytes().is_err(), "assertion failed");

        // Single-byte tamper on envelope bytes must fail decode or verify.
        let Ok(mut env_bytes) = env.canonical_bytes() else {
            return Err(TestCaseError::fail("env.canonical_bytes failed"));
        };
        if !env_bytes.is_empty() {
            let pos = flip_idx % env_bytes.len();
            env_bytes[pos] ^= 0x01;
            let tampered_ok = SidecarEnvelopeV1::decode(&env_bytes)
                .and_then(|dec| dec.verify(&ProfileDispatch::default()))
                .is_ok();
            prop_assert!(!tampered_ok, "assertion failed");
        }

        // Single-byte tamper on head bytes must fail decode or verify.
        let Ok(mut head_bytes) = head.canonical_bytes() else {
            return Err(TestCaseError::fail("head.canonical_bytes failed"));
        };
        if !head_bytes.is_empty() {
            let pos = flip_idx % head_bytes.len();
            head_bytes[pos] ^= 0x01;
            let tampered_ok = SidecarHeadV1::decode(&head_bytes)
                .and_then(|dec| dec.verify())
                .is_ok();
            prop_assert!(!tampered_ok, "assertion failed");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// End-to-end 3-module property: packs a live `BlobObjectStore` (`redb` DB
    /// backing `BlobMigrationStore`) alongside signed `SidecarEnvelopeV1` and
    /// `SidecarHeadV1` files into an `IDBUNDLE/2` node backup, verifies the
    /// archive, restores into a fresh directory, and verifies both the restored
    /// `BlobMigrationStore` tables and the restored sidecar cryptographic chain.
    #[test]
    fn prop_node_backup_preserves_sidecar_files_and_redb_blob_migration_store(
        seed in any::<[u8; 32]>(),
        subject_bytes in prop::collection::vec(any::<u8>(), 1..64),
        node_id in label_strategy(),
        created_at in 1u64..100_000u64,
        view in view_map_strategy(),
    ) {
        let Ok(tmp) = tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let data_root = tmp.path().join("node-data");
        if fs::create_dir_all(&data_root).is_err() {
            return Err(TestCaseError::fail("failed to create node-data dir"));
        }

        // 1. Initialize a real redb BlobObjectStore with migration tables.
        let db_path = data_root.join("blobs.redb");
        {
            let Ok(blob_store) = BlobObjectStore::open(&db_path) else {
                return Err(TestCaseError::fail("BlobObjectStore::open failed"));
            };
            let mig_store = BlobMigrationStore::new(&blob_store);
            let Ok(migs) = mig_store.list_migrations() else {
                return Err(TestCaseError::fail("list_migrations failed"));
            };
            prop_assert!(migs.is_empty(), "assertion failed");
        }

        // 2. Persist signed sidecar snapshot envelope + head in data_root.
        let Ok((env, head)) = build_signed_sidecar_pair(
            seed,
            &subject_bytes,
            "ns-backup",
            "tenant-backup",
            "ctx-backup",
            "signer-backup",
            created_at,
            &view,
        ) else {
            return Err(TestCaseError::fail("build_signed_sidecar_pair failed"));
        };
        let Ok(snap_id) = env.snapshot_id() else {
            return Err(TestCaseError::fail("env.snapshot_id failed"));
        };
        let snap_filename = snapshot_file_name(&snap_id);
        let Ok(env_bytes) = env.canonical_bytes() else {
            return Err(TestCaseError::fail("env.canonical_bytes failed"));
        };
        let Ok(head_bytes) = head.canonical_bytes() else {
            return Err(TestCaseError::fail("head.canonical_bytes failed"));
        };
        if fs::write(data_root.join(&snap_filename), &env_bytes).is_err()
            || fs::write(data_root.join(HEAD_FILE_NAME), &head_bytes).is_err()
        {
            return Err(TestCaseError::fail("failed writing sidecar files"));
        }

        // 3. Create, verify, and restore the IDBUNDLE/2 archive.
        let archive_path = tmp.path().join("node.idbundle");
        let opts = NodeBackupOptions::new(node_id.clone(), created_at);
        let Ok(summary) = create_node_backup(&data_root, &archive_path, &opts) else {
            return Err(TestCaseError::fail("create_node_backup failed"));
        };
        prop_assert_eq!(summary.node_id, node_id);
        prop_assert!(summary.entry_count >= 3, "assertion failed");

        let Ok(verif) = verify_node_backup(&archive_path) else {
            return Err(TestCaseError::fail("verify_node_backup failed"));
        };
        prop_assert_eq!(verif.archive_blake3, summary.archive_blake3);

        let restore_root = tmp.path().join("node-restored");
        let Ok(restore_summary) =
            restore_node_backup(&archive_path, &restore_root, &NodeRestoreOptions::default())
        else {
            return Err(TestCaseError::fail("restore_node_backup failed"));
        };
        prop_assert_eq!(restore_summary.restored_entries, summary.entry_count);

        // 4. Re-open restored BlobMigrationStore and verify restored sidecar chain.
        let Ok(restored_store) = BlobObjectStore::open(restore_root.join("blobs.redb")) else {
            return Err(TestCaseError::fail("re-opening restored blobs.redb failed"));
        };
        let restored_mig = BlobMigrationStore::new(&restored_store);
        let Ok(restored_pins) = restored_mig.active_migration_pins() else {
            return Err(TestCaseError::fail("restored active_migration_pins failed"));
        };
        prop_assert!(restored_pins.is_empty(), "assertion failed");

        let Ok(restored_env_raw) = fs::read(restore_root.join(&snap_filename)) else {
            return Err(TestCaseError::fail("missing restored sidecar envelope file"));
        };
        let Ok(restored_head_raw) = fs::read(restore_root.join(HEAD_FILE_NAME)) else {
            return Err(TestCaseError::fail("missing restored sidecar head file"));
        };
        let Ok(restored_env) = SidecarEnvelopeV1::decode(&restored_env_raw) else {
            return Err(TestCaseError::fail("restored SidecarEnvelopeV1 decode failed"));
        };
        let Ok(restored_head) = SidecarHeadV1::decode(&restored_head_raw) else {
            return Err(TestCaseError::fail("restored SidecarHeadV1 decode failed"));
        };
        prop_assert!(restored_env.verify(&ProfileDispatch::default()).is_ok(), "assertion failed");
        prop_assert!(restored_head.verify().is_ok(), "assertion failed");
        prop_assert_eq!(restored_env, env);
        prop_assert_eq!(restored_head, head);
    }

    /// Verifies that flipping any single byte in an `IDBUNDLE/2` archive causes
    /// both `verify_node_backup` and `restore_node_backup` to fail closed without
    /// creating `target_root`.
    #[test]
    fn prop_node_backup_detects_single_byte_archive_tamper_and_leaves_target_untouched(
        payload in prop::collection::vec(any::<u8>(), 16..256),
        flip_idx in 0usize..4096usize,
    ) {
        let Ok(tmp) = tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let data_root = tmp.path().join("src");
        if fs::create_dir_all(&data_root).is_err() {
            return Err(TestCaseError::fail("failed to create src dir"));
        }
        if fs::write(data_root.join("sample.bin"), &payload).is_err() {
            return Err(TestCaseError::fail("failed to write sample.bin"));
        }
        let archive_path = tmp.path().join("backup.idbundle");
        let opts = NodeBackupOptions::new("node-tamper-test", 10);
        if create_node_backup(&data_root, &archive_path, &opts).is_err() {
            return Err(TestCaseError::fail("create_node_backup failed"));
        }

        let Ok(mut raw) = fs::read(&archive_path) else {
            return Err(TestCaseError::fail("failed reading archive bytes"));
        };
        if !raw.is_empty() {
            let pos = flip_idx % raw.len();
            raw[pos] ^= 0x01;
            if fs::write(&archive_path, &raw).is_err() {
                return Err(TestCaseError::fail("failed writing tampered archive"));
            }
            prop_assert!(verify_node_backup(&archive_path).is_err(), "assertion failed");

            let target_root = tmp.path().join("should-not-exist");
            prop_assert!(
                restore_node_backup(&archive_path, &target_root, &NodeRestoreOptions::default())
                    .is_err()
            , "assertion failed");
            prop_assert!(!target_root.exists(), "assertion failed");
        }
    }

    /// Verifies `compact_node_redb_stores` byte-accounting invariants on a live
    /// `BlobObjectStore` and validates `BlobMigrationStore::abort_migration`
    /// input-reason bounds (`MAX_ABORT_REASON_BYTES`, whitespace, control chars).
    #[test]
    fn prop_compact_node_redb_stores_and_blob_migration_abort_reason_bounds(
        plan_bytes in any::<[u8; 32]>(),
        extra_len in 1usize..64usize,
        ctrl_byte in 0u8..0x20u8,
    ) {
        let Ok(tmp) = tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let db_path = tmp.path().join("blobs.redb");
        {
            let Ok(blob_store) = BlobObjectStore::open(&db_path) else {
                return Err(TestCaseError::fail("BlobObjectStore::open failed"));
            };
            let mig_store = BlobMigrationStore::new(&blob_store);
            let plan_id = MigrationPlanId::new(plan_bytes);

            // Empty/whitespace-only, control-byte, and over-limit abort reasons must fail
            // with InvalidAbortReason before looking up the plan.
            let empty_err = mig_store.abort_migration(&plan_id, "   ", 100);
            prop_assert!(matches!(
                empty_err,
                Err(BlobMigrationStoreError::InvalidAbortReason)
            ), "assertion failed");

            let ctrl_reason = format!("bad{}reason", char::from(ctrl_byte));
            let ctrl_err = mig_store.abort_migration(&plan_id, &ctrl_reason, 100);
            prop_assert!(matches!(
                ctrl_err,
                Err(BlobMigrationStoreError::InvalidAbortReason)
            ), "assertion failed");

            let long_reason = "r".repeat(MAX_ABORT_REASON_BYTES + extra_len);
            let long_err = mig_store.abort_migration(&plan_id, &long_reason, 100);
            prop_assert!(matches!(
                long_err,
                Err(BlobMigrationStoreError::InvalidAbortReason)
            ), "assertion failed");

            // Valid reason on an unknown plan_id must return MigrationNotFound.
            let valid_err = mig_store.abort_migration(&plan_id, "operator-cancelled", 100);
            prop_assert!(matches!(
                valid_err,
                Err(BlobMigrationStoreError::MigrationNotFound(id)) if id == plan_id
            ), "assertion failed");
        }

        // Compact the redb store and verify reclaimed-bytes accounting invariants.
        let Ok(report) = compact_node_redb_stores(tmp.path()) else {
            return Err(TestCaseError::fail("compact_node_redb_stores failed"));
        };
        prop_assert_eq!(report.stores.len(), 1);
        prop_assert_eq!(
            report.total_reclaimed_bytes,
            report.total_before_bytes.saturating_sub(report.total_after_bytes)
        );
    }
}
