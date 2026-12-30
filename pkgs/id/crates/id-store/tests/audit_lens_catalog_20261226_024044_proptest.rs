//! Property-based audit tests for `id_store::lens_catalog`.
//!
//! Validates canonical CBOR order-independence and round-trips, `SameSchema`
//! and `Conflict` rejection without leaking blobs to the backend,
//! `BackendMismatch` and `Missing` detection on commit/load, strict rejection
//! of non-canonical/wrong-version/truncated/malformed CBOR catalogs, and
//! end-to-end transitive `LensGraph` reconstruction via `load_graph`.

use std::collections::BTreeMap;
use std::sync::Mutex;

use futures_lite::future::block_on;
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile, Id};
use id_core::schema_lens::{RenameLens, SchemaPlan, SchemaStep};
use id_core::schema_lens_graph::GraphError;
use id_store::content_store::BlobBackend;
use id_store::lens_catalog::{CATALOG_VERSION, CatalogError, LensCatalog};
use iroh_blobs::Hash;
use proptest::prelude::*;
use serde_json::json;

#[derive(Debug, Default)]
struct MemBackend {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
    corrupt_on_read: bool,
    lie_on_commit: bool,
}

impl MemBackend {
    fn blob_count(&self) -> usize {
        self.blobs.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    fn snapshot_corrupting(&self) -> Self {
        let cloned = self
            .blobs
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        Self {
            blobs: Mutex::new(cloned),
            corrupt_on_read: true,
            lie_on_commit: false,
        }
    }
}

impl BlobBackend for MemBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("backend mutex poisoned"))?;
        Ok(guard.contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("backend mutex poisoned"))?;
        let held = guard.get(hash.as_bytes()).cloned();
        Ok(held.map(|mut bytes| {
            if self.corrupt_on_read {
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
            .map_err(|_| anyhow::anyhow!("backend mutex poisoned"))?;
        guard.insert(*hash.as_bytes(), bytes);
        if self.lie_on_commit {
            let mut wrong = *hash.as_bytes();
            wrong[0] ^= 0xff;
            Ok(Hash::from_bytes(wrong))
        } else {
            Ok(hash)
        }
    }
}

fn schema_id(tag: u32) -> Option<ContentId> {
    ContentId::of_bytes(
        HashProfile::RawBlake3_256,
        format!("schema-{tag}").as_bytes(),
    )
    .ok()
}

fn rename_plan(from: &str, to: &str) -> Option<SchemaPlan> {
    let lens = RenameLens::new(from, to).ok()?;
    SchemaPlan::new(vec![SchemaStep::Rename(lens)]).ok()
}

proptest! {
    #[test]
    fn prop_publish_order_independence_and_canonical_roundtrip(
        count in 1u32..=6,
    ) {
        let backend = MemBackend::default();
        let mut pairs = Vec::new();
        for idx in 0..count {
            let from_tag = idx.saturating_mul(2).saturating_add(1);
            let to_tag = idx.saturating_mul(2).saturating_add(2);
            let (Some(from), Some(to), Some(plan)) = (
                schema_id(from_tag),
                schema_id(to_tag),
                rename_plan(&format!("f{idx}"), &format!("t{idx}")),
            ) else {
                prop_assert!(false, "fixture construction must succeed");
                return Ok(());
            };
            pairs.push((from, to, plan));
        }

        let mut fwd = LensCatalog::new();
        for (from, to, plan) in &pairs {
            let res = block_on(fwd.publish(&backend, from, to, plan));
            prop_assert!(res.is_ok());
        }

        let mut rev = LensCatalog::new();
        for (from, to, plan) in pairs.iter().rev() {
            let res = block_on(rev.publish(&backend, from, to, plan));
            prop_assert!(res.is_ok());
        }

        prop_assert_eq!(&fwd, &rev);
        prop_assert_eq!(fwd.len(), pairs.len());
        prop_assert!(!fwd.is_empty());

        let fwd_bytes = fwd.encode();
        let rev_bytes = rev.encode();
        prop_assert!(fwd_bytes.is_ok());
        prop_assert_eq!(&fwd_bytes, &rev_bytes);

        if let Ok(encoded) = fwd_bytes {
            prop_assert_eq!(LensCatalog::decode(&encoded), Ok(fwd.clone()));
        }

        // Re-publishing the exact same plan for an existing pair is idempotent.
        if let Some((from, to, plan)) = pairs.first() {
            let before_len = fwd.len();
            let dup = block_on(fwd.publish(&backend, from, to, plan));
            prop_assert!(dup.is_ok());
            prop_assert_eq!(fwd.len(), before_len);
        }
    }

    #[test]
    fn prop_same_schema_and_conflict_refused_without_storing_blobs(
        s1_tag in 1u32..1000,
        delta in 1u32..1000,
    ) {
        let s2_tag = s1_tag.saturating_add(delta);
        let (Some(s1), Some(s2), Some(plan_a), Some(plan_b)) = (
            schema_id(s1_tag),
            schema_id(s2_tag),
            rename_plan("alpha", "beta"),
            rename_plan("alpha", "gamma"),
        ) else {
            prop_assert!(false, "fixture construction must succeed");
            return Ok(());
        };

        let backend = MemBackend::default();
        let mut catalog = LensCatalog::new();

        // Same-schema publish is refused before touching backend.
        let same_res = block_on(catalog.publish(&backend, &s1, &s1, &plan_a));
        prop_assert_eq!(same_res, Err(CatalogError::Graph(GraphError::SameSchema)));
        prop_assert_eq!(backend.blob_count(), 0);
        prop_assert!(catalog.is_empty());

        // Valid publish commits once.
        let ok_res = block_on(catalog.publish(&backend, &s1, &s2, &plan_a));
        prop_assert!(ok_res.is_ok());
        let after_first = backend.blob_count();
        prop_assert_eq!(after_first, 1);

        // Reverse pair and conflicting plan for the same pair both fail without writing blobs.
        let rev_res = block_on(catalog.publish(&backend, &s2, &s1, &plan_b));
        prop_assert_eq!(rev_res, Err(CatalogError::Graph(GraphError::Conflict)));
        prop_assert_eq!(backend.blob_count(), after_first);

        let conflict_res = block_on(catalog.publish(&backend, &s1, &s2, &plan_b));
        prop_assert_eq!(conflict_res, Err(CatalogError::Graph(GraphError::Conflict)));
        prop_assert_eq!(backend.blob_count(), after_first);
    }

    #[test]
    fn prop_backend_mismatch_and_missing_blobs_detected(
        s1_tag in 1u32..500,
        delta in 1u32..500,
    ) {
        let s2_tag = s1_tag.saturating_add(delta);
        let (Some(s1), Some(s2), Some(plan)) = (
            schema_id(s1_tag),
            schema_id(s2_tag),
            rename_plan("old_field", "new_field"),
        ) else {
            prop_assert!(false, "fixture construction must succeed");
            return Ok(());
        };

        // Lying backend hash on commit is rejected and does not mutate catalog.
        let lying = MemBackend {
            blobs: Mutex::new(BTreeMap::new()),
            corrupt_on_read: false,
            lie_on_commit: true,
        };
        let mut cat_lying = LensCatalog::new();
        let lie_res = block_on(cat_lying.publish(&lying, &s1, &s2, &plan));
        prop_assert_eq!(lie_res, Err(CatalogError::BackendMismatch));
        prop_assert!(cat_lying.is_empty());

        // Honest publish, then corrupting read and empty backend load checks.
        let honest = MemBackend::default();
        let mut catalog = LensCatalog::new();
        prop_assert!(block_on(catalog.publish(&honest, &s1, &s2, &plan)).is_ok());
        prop_assert!(block_on(catalog.load_graph(&honest)).is_ok());

        let corrupting = honest.snapshot_corrupting();
        prop_assert_eq!(
            block_on(catalog.load_graph(&corrupting)).err(),
            Some(CatalogError::BackendMismatch)
        );

        let empty = MemBackend::default();
        prop_assert!(matches!(
            block_on(catalog.load_graph(&empty)),
            Err(CatalogError::Missing(_))
        ));
    }

    #[test]
    fn prop_decode_rejects_wrong_version_unsorted_duplicates_and_truncation(
        bad_version in prop_oneof![Just(0u64), 2u64..1000],
        trunc_ratio in 0usize..100,
    ) {
        let backend = MemBackend::default();
        let (Some(s1), Some(s2), Some(s3), Some(p1), Some(p2)) = (
            schema_id(1),
            schema_id(2),
            schema_id(3),
            rename_plan("a", "b"),
            rename_plan("b", "c"),
        ) else {
            prop_assert!(false, "fixture construction must succeed");
            return Ok(());
        };

        let mut catalog = LensCatalog::new();
        prop_assert!(block_on(catalog.publish(&backend, &s1, &s2, &p1)).is_ok());
        prop_assert!(block_on(catalog.publish(&backend, &s2, &s3, &p2)).is_ok());
        let Ok(bytes) = catalog.encode() else {
            prop_assert!(false, "encode must succeed");
            return Ok(());
        };

        // Any strict prefix truncation must be rejected cleanly.
        if !bytes.is_empty() {
            let cut = trunc_ratio % bytes.len();
            prop_assert!(matches!(
                LensCatalog::decode(&bytes[..cut]),
                Err(CatalogError::Malformed(_))
            ));
        }

        let Ok(Value::Array(top)) = decode_canonical(&bytes) else {
            prop_assert!(false, "encoded catalog must be CBOR array");
            return Ok(());
        };

        // Wrong version.
        let mut wrong_ver = top.clone();
        wrong_ver[0] = Value::UInt(bad_version);
        if let Ok(raw) = encode_canonical(&Value::Array(wrong_ver)) {
            prop_assert_eq!(
                LensCatalog::decode(&raw),
                Err(CatalogError::Malformed("version"))
            );
        }

        // Unsorted entries.
        let mut unsorted = top.clone();
        if let Some(Value::Array(entries)) = unsorted.get_mut(1) {
            entries.reverse();
        }
        if let Ok(raw) = encode_canonical(&Value::Array(unsorted)) {
            prop_assert_eq!(
                LensCatalog::decode(&raw),
                Err(CatalogError::Malformed("not canonical"))
            );
        }

        // Duplicate entry.
        let mut dup = top;
        if let Some(Value::Array(entries)) = dup.get_mut(1)
            && let Some(first) = entries.first().cloned()
        {
            entries.push(first);
        }
        if let Ok(raw) = encode_canonical(&Value::Array(dup)) {
            prop_assert_eq!(
                LensCatalog::decode(&raw),
                Err(CatalogError::Graph(GraphError::Conflict))
            );
        }
    }

    #[test]
    fn prop_decode_rejects_bad_digest_lengths_and_invalid_schema_ids(
        bad_len in prop_oneof![0usize..32, 33usize..=64],
        bad_id in prop::collection::vec(any::<u8>(), 0..=8),
    ) {
        let (Some(s1), Some(s2)) = (schema_id(10), schema_id(20)) else {
            prop_assert!(false, "schema ids must construct");
            return Ok(());
        };
        let s1_bytes = Id::Content(s1).to_bytes();
        let s2_bytes = Id::Content(s2).to_bytes();

        // Bad plan_hash digest length.
        let bad_plan_hash = Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![Value::Array(vec![
                Value::Bytes(s1_bytes.clone()),
                Value::Bytes(s2_bytes.clone()),
                Value::Bytes(vec![0xaa; bad_len]),
                Value::Bytes(vec![0xbb; 32]),
            ])]),
        ]);
        if let Ok(raw) = encode_canonical(&bad_plan_hash) {
            prop_assert_eq!(
                LensCatalog::decode(&raw),
                Err(CatalogError::Malformed("digest"))
            );
        }

        // Bad blob digest length.
        let bad_blob = Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![Value::Array(vec![
                Value::Bytes(s1_bytes),
                Value::Bytes(s2_bytes.clone()),
                Value::Bytes(vec![0xaa; 32]),
                Value::Bytes(vec![0xbb; bad_len]),
            ])]),
        ]);
        if let Ok(raw) = encode_canonical(&bad_blob) {
            prop_assert_eq!(
                LensCatalog::decode(&raw),
                Err(CatalogError::Malformed("digest"))
            );
        }

        // Invalid schema ID bytes.
        let bad_schema = Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![Value::Array(vec![
                Value::Bytes(bad_id),
                Value::Bytes(s2_bytes),
                Value::Bytes(vec![0xaa; 32]),
                Value::Bytes(vec![0xbb; 32]),
            ])]),
        ]);
        if let Ok(raw) = encode_canonical(&bad_schema) {
            prop_assert_eq!(
                LensCatalog::decode(&raw),
                Err(CatalogError::Malformed("schema id"))
            );
        }
    }

    #[test]
    fn prop_load_graph_rebuilds_transitive_rename_chain(
        hops in 1u32..=5,
        payload in "[a-zA-Z0-9_-]{1,24}",
    ) {
        let backend = MemBackend::default();
        let mut catalog = LensCatalog::new();

        // Publish hops in reverse order to verify graph assembly is order-independent.
        for step in (0..hops).rev() {
            let next = step.saturating_add(1);
            let (Some(from), Some(to), Some(plan)) = (
                schema_id(step),
                schema_id(next),
                rename_plan(&format!("field_{step}"), &format!("field_{next}")),
            ) else {
                prop_assert!(false, "chain fixture must construct");
                return Ok(());
            };
            prop_assert!(block_on(catalog.publish(&backend, &from, &to, &plan)).is_ok());
        }

        let Ok(encoded) = catalog.encode() else {
            prop_assert!(false, "encode must succeed");
            return Ok(());
        };
        let Ok(decoded) = LensCatalog::decode(&encoded) else {
            prop_assert!(false, "decode must succeed");
            return Ok(());
        };
        let Ok(graph) = block_on(decoded.load_graph(&backend)) else {
            prop_assert!(false, "load_graph must succeed");
            return Ok(());
        };

        let (Some(start), Some(end)) = (schema_id(0), schema_id(hops)) else {
            prop_assert!(false, "endpoints must construct");
            return Ok(());
        };
        let input = json!({ "field_0": payload });
        let end_key = format!("field_{hops}");
        let expected = json!({ end_key: payload });
        prop_assert_eq!(graph.translate(&start, &end, &input), Ok(expected));
    }
}
