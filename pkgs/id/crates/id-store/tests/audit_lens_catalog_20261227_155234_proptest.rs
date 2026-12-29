//! Property-based audit tests for `id_store::lens_catalog`.
//!
//! Covers order-independent canonical CBOR encoding/decoding, `LensGraph`
//! translation round-trips, fail-closed self-edge/reverse-edge/conflict
//! admission without stray blob writes, dishonest/tampered/missing backend
//! rejection, arbitrary-byte decode canonicality, and forged `plan_hash`
//! detection on `load_graph`.

use std::collections::BTreeMap;
use std::sync::Mutex;

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile, Id};
use id_core::schema_lens::{RenameLens, SchemaPlan, SchemaStep};
use id_core::schema_lens_graph::{BlobError, GraphError};
use id_store::content_store::BlobBackend;
use id_store::lens_catalog::{CATALOG_VERSION, CatalogError, LensCatalog};
use iroh_blobs::Hash;
use proptest::prelude::*;
use serde_json::json;

#[derive(Debug, Default)]
struct MemBackend {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
    wrong_commit_hash: bool,
    tamper_xor: u8,
}

impl MemBackend {
    fn blob_count(&self) -> Result<usize, TestCaseError> {
        self.blobs
            .lock()
            .map(|m| m.len())
            .map_err(|_| TestCaseError::fail("mutex poisoned"))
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
            if self.tamper_xor != 0 {
                if let Some(first) = bytes.first_mut() {
                    *first ^= self.tamper_xor;
                } else {
                    bytes.push(self.tamper_xor);
                }
            }
            bytes
        }))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        if self.wrong_commit_hash {
            return Ok(Hash::new(b"dishonest-backend-hash"));
        }
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("backend mutex poisoned"))?;
        guard.insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

fn schema_id(tag: u32) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(
        HashProfile::RawBlake3_256,
        format!("schema-{tag}").as_bytes(),
    )
    .map_err(|_| TestCaseError::fail("failed to build ContentId"))
}

fn rename_plan(from: &str, to: &str) -> Result<SchemaPlan, TestCaseError> {
    let lens =
        RenameLens::new(from, to).map_err(|_| TestCaseError::fail("failed to build RenameLens"))?;
    SchemaPlan::new(vec![SchemaStep::Rename(lens)])
        .map_err(|_| TestCaseError::fail("failed to build SchemaPlan"))
}

fn build_rt() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .map_err(|_| TestCaseError::fail("failed to build tokio runtime"))
}

proptest! {
    #[test]
    fn prop_publish_order_independence_and_canonical_roundtrip(
        chain_len in 2usize..=5usize,
        base_tag in 1u32..=1000u32,
        val in "[a-zA-Z0-9_]{1,12}",
    ) {
        let rt = build_rt()?;
        let mut schemas = Vec::with_capacity(chain_len);
        for i in 0..chain_len {
            let offset = u32::try_from(i).unwrap_or(0);
            schemas.push(schema_id(base_tag.saturating_add(offset))?);
        }

        let mut edges = Vec::new();
        for i in 0..(chain_len - 1) {
            let Some(from_s) = schemas.get(i).copied() else {
                return Err(TestCaseError::fail("missing source schema"));
            };
            let Some(to_s) = schemas.get(i + 1).copied() else {
                return Err(TestCaseError::fail("missing target schema"));
            };
            let plan = rename_plan(&format!("f_{i}"), &format!("f_{}", i + 1))?;
            edges.push((from_s, to_s, plan));
        }

        let backend_a = MemBackend::default();
        let backend_b = MemBackend::default();
        let mut cat_a = LensCatalog::new();
        let mut cat_b = LensCatalog::new();

        rt.block_on(async {
            for (from_s, to_s, plan) in &edges {
                let res = cat_a.publish(&backend_a, from_s, to_s, plan).await;
                prop_assert!(res.is_ok());
            }
            for (from_s, to_s, plan) in edges.iter().rev() {
                let res = cat_b.publish(&backend_b, from_s, to_s, plan).await;
                prop_assert!(res.is_ok());
            }
            Ok(())
        })?;

        prop_assert_eq!(cat_a.len(), edges.len());
        prop_assert!(!cat_a.is_empty());
        prop_assert_eq!(&cat_a, &cat_b);

        let Ok(bytes_a) = cat_a.encode() else {
            return Err(TestCaseError::fail("cat_a.encode failed"));
        };
        let Ok(bytes_b) = cat_b.encode() else {
            return Err(TestCaseError::fail("cat_b.encode failed"));
        };
        prop_assert_eq!(&bytes_a, &bytes_b);
        prop_assert_eq!(LensCatalog::decode(&bytes_a), Ok(cat_a.clone()));

        let graph = rt.block_on(cat_a.load_graph(&backend_a));
        let Ok(graph) = graph else {
            return Err(TestCaseError::fail("load_graph failed on valid catalog"));
        };
        let Some(first_s) = schemas.first() else {
            return Err(TestCaseError::fail("missing first schema"));
        };
        let Some(last_s) = schemas.last() else {
            return Err(TestCaseError::fail("missing last schema"));
        };
        let input = json!({ "f_0": val.clone() });
        let expected_field = format!("f_{}", chain_len - 1);
        let mut expected_map = serde_json::Map::new();
        expected_map.insert(expected_field, serde_json::Value::String(val));
        prop_assert_eq!(
            graph.translate(first_s, last_s, &input),
            Ok(serde_json::Value::Object(expected_map))
        );
    }

    #[test]
    fn prop_self_edge_reverse_edge_and_conflicting_plan_refused_without_storing(
        tag_a in 1u32..=500u32,
        delta in 1u32..=500u32,
    ) {
        let rt = build_rt()?;
        let s_a = schema_id(tag_a)?;
        let s_b = schema_id(tag_a.saturating_add(delta))?;
        let plan1 = rename_plan("alpha", "beta")?;
        let plan2 = rename_plan("alpha", "gamma")?;

        let backend = MemBackend::default();
        let mut catalog = LensCatalog::new();

        // Self-edge refused without storing any blob.
        let self_res = rt.block_on(catalog.publish(&backend, &s_a, &s_a, &plan1));
        prop_assert_eq!(self_res, Err(CatalogError::Graph(GraphError::SameSchema)));
        prop_assert_eq!(backend.blob_count()?, 0);
        prop_assert!(catalog.is_empty());

        // Valid publish stores 1 blob.
        let Ok(entry) = rt.block_on(catalog.publish(&backend, &s_a, &s_b, &plan1)) else {
            return Err(TestCaseError::fail("valid publish failed"));
        };
        prop_assert_eq!(backend.blob_count()?, 1);
        prop_assert_eq!(catalog.len(), 1);

        // Idempotent re-publish succeeds and keeps len == 1.
        let dup_res = rt.block_on(catalog.publish(&backend, &s_a, &s_b, &plan1));
        prop_assert_eq!(dup_res, Ok(entry));
        prop_assert_eq!(catalog.len(), 1);

        // Conflicting plan for same pair refused without storing new blob.
        let conflict_res = rt.block_on(catalog.publish(&backend, &s_a, &s_b, &plan2));
        prop_assert_eq!(conflict_res, Err(CatalogError::Graph(GraphError::Conflict)));
        prop_assert_eq!(backend.blob_count()?, 1);

        // Reverse-direction plan refused without storing new blob.
        let rev_res = rt.block_on(catalog.publish(&backend, &s_b, &s_a, &plan2));
        prop_assert_eq!(rev_res, Err(CatalogError::Graph(GraphError::Conflict)));
        prop_assert_eq!(backend.blob_count()?, 1);
    }

    #[test]
    fn prop_backend_hash_mismatch_tampering_and_missing_blobs_fail_closed(
        tag_a in 1u32..=500u32,
        delta in 1u32..=500u32,
        tamper_xor in 1u8..=255u8,
    ) {
        let rt = build_rt()?;
        let s_a = schema_id(tag_a)?;
        let s_b = schema_id(tag_a.saturating_add(delta))?;
        let plan = rename_plan("src_k", "dst_k")?;

        // Dishonest commit hash is rejected and catalog stays empty.
        let dishonest = MemBackend {
            wrong_commit_hash: true,
            ..MemBackend::default()
        };
        let mut cat_bad = LensCatalog::new();
        let bad_res = rt.block_on(cat_bad.publish(&dishonest, &s_a, &s_b, &plan));
        prop_assert_eq!(bad_res, Err(CatalogError::BackendMismatch));
        prop_assert!(cat_bad.is_empty());

        // Valid publish followed by missing-blob and tampered-blob load_graph checks.
        let honest = MemBackend::default();
        let mut catalog = LensCatalog::new();
        let Ok(entry) = rt.block_on(catalog.publish(&honest, &s_a, &s_b, &plan)) else {
            return Err(TestCaseError::fail("honest publish failed"));
        };

        let empty_backend = MemBackend::default();
        let missing_res = rt.block_on(catalog.load_graph(&empty_backend));
        prop_assert_eq!(missing_res.err(), Some(CatalogError::Missing(entry.blob)));

        let cloned_map = honest
            .blobs
            .lock()
            .map(|m| m.clone())
            .map_err(|_| TestCaseError::fail("mutex poisoned"))?;
        let tampering = MemBackend {
            blobs: Mutex::new(cloned_map),
            wrong_commit_hash: false,
            tamper_xor,
        };
        let tamper_res = rt.block_on(catalog.load_graph(&tampering));
        prop_assert_eq!(tamper_res.err(), Some(CatalogError::BackendMismatch));
    }

    #[test]
    fn prop_decode_rejects_arbitrary_non_canonical_and_malformed_inputs(
        raw in prop::collection::vec(any::<u8>(), 0..=128),
        bad_version in (CATALOG_VERSION + 1)..=1_000u64,
        tag_a in 1u32..=300u32,
        delta in 1u32..=300u32,
    ) {
        // Arbitrary bytes never panic; any decoded catalog re-encodes identically.
        if let Ok(decoded) = LensCatalog::decode(&raw) {
            prop_assert_eq!(decoded.encode(), Ok(raw));
        }

        // Unsupported version is rejected.
        let Ok(bad_ver_bytes) = encode_canonical(&Value::Array(vec![
            Value::UInt(bad_version),
            Value::Array(Vec::new()),
        ])) else {
            return Err(TestCaseError::fail("encode_canonical failed"));
        };
        prop_assert_eq!(
            LensCatalog::decode(&bad_ver_bytes),
            Err(CatalogError::Malformed("version"))
        );

        // Duplicate entries in wire CBOR are rejected with GraphError::Conflict.
        let s_a = schema_id(tag_a)?;
        let s_b = schema_id(tag_a.saturating_add(delta))?;
        let entry_val = Value::Array(vec![
            Value::Bytes(Id::Content(s_a).to_bytes()),
            Value::Bytes(Id::Content(s_b).to_bytes()),
            Value::Bytes(vec![1u8; 32]),
            Value::Bytes(vec![2u8; 32]),
        ]);
        let Ok(dup_bytes) = encode_canonical(&Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![entry_val.clone(), entry_val]),
        ])) else {
            return Err(TestCaseError::fail("encode_canonical failed"));
        };
        prop_assert_eq!(
            LensCatalog::decode(&dup_bytes),
            Err(CatalogError::Graph(GraphError::Conflict))
        );
    }

    #[test]
    fn prop_decode_rejects_forged_plan_hash_on_load_graph(
        tag_a in 1u32..=500u32,
        delta in 1u32..=500u32,
    ) {
        let rt = build_rt()?;
        let s_a = schema_id(tag_a)?;
        let s_b = schema_id(tag_a.saturating_add(delta))?;
        let real_plan = rename_plan("old_name", "new_name")?;
        let other_plan = rename_plan("old_name", "other_name")?;

        let backend = MemBackend::default();
        let mut catalog = LensCatalog::new();
        let Ok(entry) = rt.block_on(catalog.publish(&backend, &s_a, &s_b, &real_plan)) else {
            return Err(TestCaseError::fail("publish failed"));
        };

        // Construct canonical v1 catalog bytes with real blob hash but forged plan_hash.
        let forged_entry = Value::Array(vec![
            Value::Bytes(Id::Content(s_a).to_bytes()),
            Value::Bytes(Id::Content(s_b).to_bytes()),
            Value::Bytes(other_plan.plan_hash().to_vec()),
            Value::Bytes(entry.blob.to_vec()),
        ]);
        let Ok(forged_bytes) = encode_canonical(&Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(vec![forged_entry]),
        ])) else {
            return Err(TestCaseError::fail("encode_canonical failed"));
        };

        let Ok(forged_catalog) = LensCatalog::decode(&forged_bytes) else {
            return Err(TestCaseError::fail("syntactically valid forged catalog failed decode"));
        };
        let load_res = rt.block_on(forged_catalog.load_graph(&backend));
        prop_assert_eq!(
            load_res.err(),
            Some(CatalogError::Blob(BlobError::WrongName))
        );
    }
}
