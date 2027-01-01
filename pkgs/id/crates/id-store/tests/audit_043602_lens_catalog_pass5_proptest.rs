//! Pass 5 Batch 27 (`043602`) property-based tests for `id_store::lens_catalog`.
//!
//! Validates canonical CBOR encoding order-invariance and round-trip equality,
//! `LensCatalog::publish` refusal of self-loops, reverse edges, and conflicting
//! plans without writing to the backend, and `decode`/`load_graph` fail-closed
//! rejection of wrong versions, unsorted entries, missing blobs, and tampered
//! backend bytes.
//!
//! Refs #22021

use std::collections::BTreeMap;
use std::sync::Mutex;

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::schema_lens::{RenameLens, SchemaPlan, SchemaStep};
use id_core::schema_lens_graph::GraphError;
use id_store::content_store::BlobBackend;
use id_store::lens_catalog::{CATALOG_VERSION, CatalogError, LensCatalog};
use iroh_blobs::Hash;
use proptest::prelude::*;
use serde_json::json;

#[derive(Debug, Default)]
struct MemBlobBackend {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
    tamper_read: bool,
}

impl MemBlobBackend {
    fn count(&self) -> Result<usize, TestCaseError> {
        self.blobs
            .lock()
            .map(|guard| guard.len())
            .map_err(|_| TestCaseError::fail("MemBlobBackend mutex poisoned"))
    }
}

impl BlobBackend for MemBlobBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("MemBlobBackend mutex poisoned"))?;
        Ok(guard.contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("MemBlobBackend mutex poisoned"))?;
        Ok(guard.get(hash.as_bytes()).cloned().map(|mut bytes| {
            if self.tamper_read {
                bytes.push(0x20);
            }
            bytes
        }))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("MemBlobBackend mutex poisoned"))?;
        guard.insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

fn schema_id(tag: u32) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(
        HashProfile::RawBlake3_256,
        format!("schema-{tag}").as_bytes(),
    )
    .map_err(|err| TestCaseError::fail(format!("ContentId::of_bytes failed: {err}")))
}

fn rename_plan(from: &str, to: &str) -> Result<SchemaPlan, TestCaseError> {
    let lens = RenameLens::new(from, to)
        .map_err(|err| TestCaseError::fail(format!("RenameLens::new failed: {err:?}")))?;
    SchemaPlan::new(vec![SchemaStep::Rename(lens)])
        .map_err(|err| TestCaseError::fail(format!("SchemaPlan::new failed: {err:?}")))
}

fn run_async<F: Future<Output = Result<(), TestCaseError>>>(fut: F) -> Result<(), TestCaseError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
    rt.block_on(fut)
}

proptest! {
    #[test]
    fn publish_canonical_encoding_is_order_invariant_and_rebuilds_graph(
        s1 in 0u32..1000,
        s2 in 1000u32..2000,
        s3 in 2000u32..3000,
        field_root in "[a-z]{1,6}",
        payload_val in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let id1 = schema_id(s1)?;
        let id2 = schema_id(s2)?;
        let id3 = schema_id(s3)?;
        let f1 = format!("{field_root}_a");
        let f2 = format!("{field_root}_b");
        let f3 = format!("{field_root}_c");
        let plan12 = rename_plan(&f1, &f2)?;
        let plan23 = rename_plan(&f2, &f3)?;

        run_async(async {
            let backend = MemBlobBackend::default();

            let mut cat_ab = LensCatalog::new();
            cat_ab
                .publish(&backend, &id1, &id2, &plan12)
                .await
                .map_err(|err| TestCaseError::fail(format!("publish 1->2 failed: {err:?}")))?;
            cat_ab
                .publish(&backend, &id2, &id3, &plan23)
                .await
                .map_err(|err| TestCaseError::fail(format!("publish 2->3 failed: {err:?}")))?;
            // Idempotent re-publish of the same entry keeps catalog length unchanged.
            cat_ab
                .publish(&backend, &id1, &id2, &plan12)
                .await
                .map_err(|err| TestCaseError::fail(format!("idempotent publish failed: {err:?}")))?;

            let mut cat_ba = LensCatalog::new();
            cat_ba
                .publish(&backend, &id2, &id3, &plan23)
                .await
                .map_err(|err| TestCaseError::fail(format!("rev publish 2->3 failed: {err:?}")))?;
            cat_ba
                .publish(&backend, &id1, &id2, &plan12)
                .await
                .map_err(|err| TestCaseError::fail(format!("rev publish 1->2 failed: {err:?}")))?;

            let bytes_ab = cat_ab
                .encode()
                .map_err(|err| TestCaseError::fail(format!("encode ab failed: {err:?}")))?;
            let bytes_ba = cat_ba
                .encode()
                .map_err(|err| TestCaseError::fail(format!("encode ba failed: {err:?}")))?;
            prop_assert_eq!(&bytes_ab, &bytes_ba);
            prop_assert_eq!(cat_ab.len(), 2);

            let decoded = LensCatalog::decode(&bytes_ab)
                .map_err(|err| TestCaseError::fail(format!("decode failed: {err:?}")))?;
            prop_assert_eq!(&decoded, &cat_ab);

            let graph = decoded
                .load_graph(&backend)
                .await
                .map_err(|err| TestCaseError::fail(format!("load_graph failed: {err:?}")))?;
            let mut input_map = serde_json::Map::new();
            input_map.insert(f1, json!(payload_val.clone()));
            let mut expected_map = serde_json::Map::new();
            expected_map.insert(f3, json!(payload_val));
            prop_assert_eq!(
                graph.translate(&id1, &id3, &serde_json::Value::Object(input_map)),
                Ok(serde_json::Value::Object(expected_map))
            );
            Ok(())
        })?;
    }

    #[test]
    fn publish_rejects_self_loop_reverse_edge_and_conflicting_plan(
        s1 in 0u32..1000,
        s2 in 1000u32..2000,
        field_root in "[a-z]{1,6}",
    ) {
        let id1 = schema_id(s1)?;
        let id2 = schema_id(s2)?;
        let plan_a = rename_plan(&format!("{field_root}_x"), &format!("{field_root}_y"))?;
        let plan_b = rename_plan(&format!("{field_root}_x"), &format!("{field_root}_z"))?;

        run_async(async {
            let backend = MemBlobBackend::default();
            let mut cat = LensCatalog::new();

            // Self-loop is refused before writing any blob to the backend.
            let self_err = cat.publish(&backend, &id1, &id1, &plan_a).await;
            prop_assert_eq!(self_err, Err(CatalogError::Graph(GraphError::SameSchema)));
            prop_assert_eq!(backend.count()?, 0);
            prop_assert!(cat.is_empty());

            cat.publish(&backend, &id1, &id2, &plan_a)
                .await
                .map_err(|err| TestCaseError::fail(format!("initial publish failed: {err:?}")))?;
            prop_assert_eq!(backend.count()?, 1);

            // Reverse direction for an already-joined pair is refused.
            let rev_err = cat.publish(&backend, &id2, &id1, &plan_a).await;
            prop_assert_eq!(rev_err, Err(CatalogError::Graph(GraphError::Conflict)));

            // Different plan for the same direction is refused without adding a blob.
            let conflict_err = cat.publish(&backend, &id1, &id2, &plan_b).await;
            prop_assert_eq!(conflict_err, Err(CatalogError::Graph(GraphError::Conflict)));
            prop_assert_eq!(backend.count()?, 1);
            Ok(())
        })?;
    }

    #[test]
    fn decode_and_load_graph_fail_closed_on_malformed_missing_and_tampered_data(
        s1 in 0u32..1000,
        s2 in 1000u32..2000,
        s3 in 2000u32..3000,
        bad_version_delta in 1u64..=10,
        field_root in "[a-z]{1,6}",
    ) {
        let id1 = schema_id(s1)?;
        let id2 = schema_id(s2)?;
        let id3 = schema_id(s3)?;
        let plan12 = rename_plan(&format!("{field_root}_1"), &format!("{field_root}_2"))?;
        let plan23 = rename_plan(&format!("{field_root}_2"), &format!("{field_root}_3"))?;

        run_async(async {
            let backend = MemBlobBackend::default();
            let mut cat = LensCatalog::new();
            cat.publish(&backend, &id1, &id2, &plan12)
                .await
                .map_err(|err| TestCaseError::fail(format!("publish 1->2 failed: {err:?}")))?;
            cat.publish(&backend, &id2, &id3, &plan23)
                .await
                .map_err(|err| TestCaseError::fail(format!("publish 2->3 failed: {err:?}")))?;

            let encoded = cat
                .encode()
                .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
            let parsed = decode_canonical(&encoded)
                .map_err(|err| TestCaseError::fail(format!("decode_canonical failed: {err:?}")))?;

            let Value::Array(top) = parsed else {
                return Err(TestCaseError::fail("expected top-level CBOR array"));
            };
            let [Value::UInt(_ver), Value::Array(items)] = top.as_slice() else {
                return Err(TestCaseError::fail("unexpected top-level CBOR shape"));
            };

            // Wrong catalog version is refused.
            let bad_ver_bytes = encode_canonical(&Value::Array(vec![
                Value::UInt(CATALOG_VERSION.saturating_add(bad_version_delta)),
                Value::Array(items.clone()),
            ]))
            .map_err(|err| TestCaseError::fail(format!("encode bad ver failed: {err:?}")))?;
            prop_assert_eq!(
                LensCatalog::decode(&bad_ver_bytes),
                Err(CatalogError::Malformed("version"))
            );

            // Reversing the sorted 2-entry array is refused as non-canonical.
            let mut reversed_items = items.clone();
            reversed_items.reverse();
            let unsorted_bytes = encode_canonical(&Value::Array(vec![
                Value::UInt(CATALOG_VERSION),
                Value::Array(reversed_items),
            ]))
            .map_err(|err| TestCaseError::fail(format!("encode unsorted failed: {err:?}")))?;
            prop_assert_eq!(
                LensCatalog::decode(&unsorted_bytes),
                Err(CatalogError::Malformed("not canonical"))
            );

            // Missing blob in an empty backend fails with Missing.
            let empty_backend = MemBlobBackend::default();
            prop_assert!(matches!(
                cat.load_graph(&empty_backend).await,
                Err(CatalogError::Missing(_))
            ));

            // Tampered bytes returned by backend fail with BackendMismatch.
            let tampered = MemBlobBackend {
                blobs: Mutex::new(
                    backend
                        .blobs
                        .lock()
                        .map_err(|_| TestCaseError::fail("lock failed"))?
                        .clone(),
                ),
                tamper_read: true,
            };
            prop_assert_eq!(
                cat.load_graph(&tampered).await.err(),
                Some(CatalogError::BackendMismatch)
            );
            Ok(())
        })?;
    }
}
