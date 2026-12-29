//! Complementary property-based tests for `id_store::lens_catalog`
//! (`LensCatalog`, `CatalogEntry`, `CatalogError`, `CATALOG_VERSION`,
//! `MAX_ENTRIES`).
//!
//! Focuses on idempotent re-publish, backend error propagation on commit/read,
//! semantic `plan_hash` tampering (`CatalogError::Blob`), empty-catalog
//! canonical invariants, `MAX_ENTRIES` decode bounds, and malformed CBOR
//! resilience.
//!
//! Producer audit slice: `pkgs/id/crates/id-store/src/lens_catalog.rs`
//! (Refs #22021, Refs #23177, Refs #4405).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile, Id};
use id_core::schema_lens::{RenameLens, SchemaPlan, SchemaStep};
use id_core::schema_lens_graph::{GraphError, plan_blob};
use id_store::content_store::BlobBackend;
use id_store::lens_catalog::{CATALOG_VERSION, CatalogError, LensCatalog, MAX_ENTRIES};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug, Default, Clone)]
struct ControlledBackend {
    blobs: Arc<Mutex<BTreeMap<[u8; 32], Vec<u8>>>>,
    fail_commit: Arc<AtomicBool>,
    fail_read: Arc<AtomicBool>,
    read_calls: Arc<AtomicUsize>,
    commit_calls: Arc<AtomicUsize>,
}

impl ControlledBackend {
    fn set_fail_commit(&self, fail: bool) {
        self.fail_commit.store(fail, Ordering::SeqCst);
    }

    fn set_fail_read(&self, fail: bool) {
        self.fail_read.store(fail, Ordering::SeqCst);
    }

    fn insert_raw(&self, bytes: Vec<u8>) -> Hash {
        let hash = Hash::new(&bytes);
        self.blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(*hash.as_bytes(), bytes);
        hash
    }
}

impl BlobBackend for ControlledBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self
            .blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        self.read_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_read.load(Ordering::SeqCst) {
            anyhow::bail!("simulated read failure");
        }
        Ok(self
            .blobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(hash.as_bytes())
            .cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        self.commit_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_commit.load(Ordering::SeqCst) {
            anyhow::bail!("simulated commit failure");
        }
        Ok(self.insert_raw(bytes))
    }
}

fn run_async<F>(future: F) -> Result<F::Output, TestCaseError>
where
    F: Future,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("failed to build tokio runtime: {err}")))?;
    Ok(rt.block_on(future))
}

fn schema_id(tag: u32) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(
        HashProfile::RawBlake3_256,
        format!("audit-schema-{tag}").as_bytes(),
    )
    .map_err(|err| TestCaseError::fail(format!("ContentId failed: {err:?}")))
}

fn rename_plan(from_field: &str, to_field: &str) -> Result<SchemaPlan, TestCaseError> {
    let lens = RenameLens::new(from_field, to_field)
        .map_err(|err| TestCaseError::fail(format!("RenameLens failed: {err:?}")))?;
    SchemaPlan::new(vec![SchemaStep::Rename(lens)])
        .map_err(|err| TestCaseError::fail(format!("SchemaPlan failed: {err:?}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn idempotent_republish_preserves_catalog_while_conflicting_or_reverse_refuses(
        tag_a in 1_u32..5_000,
        tag_delta in 1_u32..5_000,
        src_field in "[a-z]{3,8}",
        dst_field_1 in "[a-z]{3,8}",
        dst_field_2 in "[a-z]{3,8}",
    ) {
        prop_assume!(src_field != dst_field_1);
        prop_assume!(src_field != dst_field_2);
        prop_assume!(dst_field_1 != dst_field_2);

        let from = schema_id(tag_a)?;
        let to = schema_id(tag_a.saturating_add(tag_delta))?;
        let plan1 = rename_plan(&src_field, &dst_field_1)?;
        let plan2 = rename_plan(&src_field, &dst_field_2)?;
        let backend = ControlledBackend::default();
        let mut catalog = LensCatalog::new();

        run_async(async {
            let e1 = catalog.publish(&backend, &from, &to, &plan1).await;
            prop_assert!(e1.is_ok());
            let Ok(entry1) = e1 else {
                return Ok::<(), TestCaseError>(());
            };
            let encoded_before = catalog.encode();
            prop_assert!(encoded_before.is_ok());

            // Exact same (from, to, plan) is idempotent.
            let e2 = catalog.publish(&backend, &from, &to, &plan1).await;
            prop_assert_eq!(e2, Ok(entry1));
            prop_assert_eq!(catalog.len(), 1);
            prop_assert_eq!(catalog.encode(), encoded_before);

            // Different plan for the same pair is refused without calling backend.commit.
            let commits_before = backend.commit_calls.load(Ordering::SeqCst);
            let conflict = catalog.publish(&backend, &from, &to, &plan2).await;
            prop_assert_eq!(conflict, Err(CatalogError::Graph(GraphError::Conflict)));
            prop_assert_eq!(backend.commit_calls.load(Ordering::SeqCst), commits_before);

            // Reverse direction (to -> from) is also refused without committing.
            let reverse = catalog.publish(&backend, &to, &from, &plan1).await;
            prop_assert_eq!(reverse, Err(CatalogError::Graph(GraphError::Conflict)));
            prop_assert_eq!(backend.commit_calls.load(Ordering::SeqCst), commits_before);
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn backend_errors_propagate_without_mutating_catalog(
        tag_a in 1_u32..5_000,
        tag_delta in 1_u32..5_000,
    ) {
        let from = schema_id(tag_a)?;
        let to = schema_id(tag_a.saturating_add(tag_delta))?;
        let plan = rename_plan("old_name", "new_name")?;
        let backend = ControlledBackend::default();
        let mut catalog = LensCatalog::new();

        run_async(async {
            // Commit failure leaves catalog empty and returns CatalogError::Backend.
            backend.set_fail_commit(true);
            let pub_err = catalog.publish(&backend, &from, &to, &plan).await;
            match pub_err {
                Err(CatalogError::Backend(msg)) => {
                    prop_assert!(msg.contains("simulated commit failure"));
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Backend error on commit failure, got {other:?}"
                    )));
                }
            }
            prop_assert!(catalog.is_empty());

            // Publish succeeds once backend recovers, then read failure propagates on load_graph.
            backend.set_fail_commit(false);
            let pub_ok = catalog.publish(&backend, &from, &to, &plan).await;
            prop_assert!(pub_ok.is_ok());
            prop_assert_eq!(catalog.len(), 1);

            backend.set_fail_read(true);
            let load_err = catalog.load_graph(&backend).await;
            match load_err {
                Err(CatalogError::Backend(msg)) => {
                    prop_assert!(msg.contains("simulated read failure"));
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Backend error on read failure, got {other:?}"
                    )));
                }
            }
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn tampered_plan_hash_with_valid_blob_digest_fails_with_blob_error(
        tag_a in 1_u32..5_000,
        tag_delta in 1_u32..5_000,
        flip_byte in 0_usize..32,
        xor_mask in 1_u8..=255,
    ) {
        let from = schema_id(tag_a)?;
        let to = schema_id(tag_a.saturating_add(tag_delta))?;
        let plan = rename_plan("alpha", "beta")?;
        let (real_plan_hash, wire_bytes) = plan_blob(&plan)
            .map_err(|err| TestCaseError::fail(format!("plan_blob failed: {err:?}")))?;

        let backend = ControlledBackend::default();
        let blob_hash = backend.insert_raw(wire_bytes);

        let mut tampered_plan_hash = real_plan_hash;
        tampered_plan_hash[flip_byte] ^= xor_mask;

        let raw_catalog = Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![Value::Array(vec![
                Value::Bytes(Id::Content(from).to_bytes()),
                Value::Bytes(Id::Content(to).to_bytes()),
                Value::Bytes(tampered_plan_hash.to_vec()),
                Value::Bytes(blob_hash.as_bytes().to_vec()),
            ])]),
        ]);
        let encoded = encode_canonical(&raw_catalog)
            .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err:?}")))?;
        let catalog = LensCatalog::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err:?}")))?;

        run_async(async {
            let res = catalog.load_graph(&backend).await;
            prop_assert!(matches!(res, Err(CatalogError::Blob(_))));
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn empty_catalog_roundtrips_and_loads_without_backend_reads(
        fail_backend in any::<bool>(),
    ) {
        let catalog = LensCatalog::new();
        prop_assert!(catalog.is_empty());
        prop_assert_eq!(catalog.len(), 0);
        prop_assert_eq!(catalog.entries().count(), 0);

        let encoded = catalog
            .encode()
            .map_err(|err| TestCaseError::fail(format!("empty encode failed: {err:?}")))?;
        let decoded = LensCatalog::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("empty decode failed: {err:?}")))?;
        prop_assert_eq!(&decoded, &catalog);

        let backend = ControlledBackend::default();
        backend.set_fail_read(fail_backend);
        run_async(async {
            let loaded = decoded.load_graph(&backend).await;
            prop_assert!(loaded.is_ok());
            prop_assert_eq!(backend.read_calls.load(Ordering::SeqCst), 0);
            Ok::<(), TestCaseError>(())
        })??;
    }

    #[test]
    fn decode_rejects_over_max_entries_and_malformed_shapes(
        extra in 1_usize..16,
        garbage in prop::collection::vec(any::<u8>(), 0..96),
        bad_entry_len in prop_oneof![0_usize..4, 5_usize..8],
    ) {
        // Exceeding MAX_ENTRIES fails immediately with Malformed("too many entries").
        let oversized = Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![Value::Null; MAX_ENTRIES + extra]),
        ]);
        let oversized_bytes = encode_canonical(&oversized)
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
        prop_assert_eq!(
            LensCatalog::decode(&oversized_bytes),
            Err(CatalogError::Malformed("too many entries"))
        );

        // Entry with wrong field arity fails with Malformed("entry").
        let bad_entry = Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![Value::Array(vec![Value::UInt(0); bad_entry_len])]),
        ]);
        let bad_entry_bytes = encode_canonical(&bad_entry)
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
        prop_assert_eq!(
            LensCatalog::decode(&bad_entry_bytes),
            Err(CatalogError::Malformed("entry"))
        );

        // Non-array top-level value fails with Malformed("not an array").
        let non_array = encode_canonical(&Value::UInt(CATALOG_VERSION))
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
        prop_assert_eq!(
            LensCatalog::decode(&non_array),
            Err(CatalogError::Malformed("not an array"))
        );

        // Arbitrary byte streams never panic on decode.
        if let Err(err) = LensCatalog::decode(&garbage) {
            prop_assert!(matches!(
                err,
                CatalogError::Malformed(_) | CatalogError::Graph(_)
            ));
        }
    }
}
