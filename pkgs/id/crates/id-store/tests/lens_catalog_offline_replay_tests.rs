//! Defensive offline-replay verification tests for `id_store::lens_catalog`.
//!
//! Covers adversarial `BlobBackend` commit-hash forgery, read-time bit-flip
//! and missing-blob rejection, `plan_hash` mismatch forgery, canonical CBOR
//! decode hardening (unsorted, duplicate, reverse-direction, self-schema,
//! malformed IDs, truncated/oversized digests, wrong version, trailing bytes),
//! idempotent replay determinism, and multi-hop offline graph reconstruction.
//!
//! Refs #22021, #23177, #4405, #3447.

#![allow(clippy::unused_async)]

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::id_shape::{ContentId, HashProfile, Id};
use id_core::schema_lens::{RenameLens, SchemaPlan, SchemaStep};
use id_core::schema_lens_graph::{BlobError, GraphError};
use id_store::content_store::BlobBackend;
use id_store::lens_catalog::{CATALOG_VERSION, CatalogError, LensCatalog};
use iroh_blobs::Hash;
use serde_json::json;

#[derive(Debug, Default)]
struct MemBackend {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
    commit_calls: AtomicUsize,
    forge_commit_hash: AtomicBool,
    flip_first_bit_on_read: AtomicBool,
    fail_reads: AtomicBool,
}

impl MemBackend {
    fn blob_count(&self) -> usize {
        self.blobs.lock().map_or(0, |guard| guard.len())
    }

    fn remove_blob(&self, digest: &[u8; 32]) {
        if let Ok(mut guard) = self.blobs.lock() {
            guard.remove(digest);
        }
    }
}

impl BlobBackend for MemBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_err| anyhow::anyhow!("backend mutex poisoned"))?;
        Ok(guard.contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        if self.fail_reads.load(Ordering::SeqCst) {
            return Err(anyhow::anyhow!("injected read failure"));
        }
        let guard = self
            .blobs
            .lock()
            .map_err(|_err| anyhow::anyhow!("backend mutex poisoned"))?;
        let held = guard.get(hash.as_bytes()).cloned();
        Ok(held.map(|mut bytes| {
            if self.flip_first_bit_on_read.load(Ordering::SeqCst)
                && let Some(first) = bytes.first_mut()
            {
                *first ^= 0x01;
            }
            bytes
        }))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        self.commit_calls.fetch_add(1, Ordering::SeqCst);
        let hash = Hash::new(&bytes);
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_err| anyhow::anyhow!("backend mutex poisoned"))?;
        guard.insert(*hash.as_bytes(), bytes);
        if self.forge_commit_hash.load(Ordering::SeqCst) {
            Ok(Hash::new(b"forged-commit-hash"))
        } else {
            Ok(hash)
        }
    }
}

fn schema_id(n: u32) -> Result<ContentId, Box<dyn std::error::Error>> {
    let id = ContentId::of_bytes(
        HashProfile::RawBlake3_256,
        format!("schema-v{n}").as_bytes(),
    )
    .map_err(|err| format!("schema_id failed: {err:?}"))?;
    Ok(id)
}

fn rename_plan(from: &str, to: &str) -> Result<SchemaPlan, Box<dyn std::error::Error>> {
    let lens = RenameLens::new(from, to).map_err(|err| format!("RenameLens failed: {err:?}"))?;
    let plan = SchemaPlan::new(vec![SchemaStep::Rename(lens)])
        .map_err(|err| format!("SchemaPlan failed: {err:?}"))?;
    Ok(plan)
}

fn encode_raw_catalog(
    version: u64,
    entries: Vec<Value>,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let bytes = encode_canonical(&Value::Array(vec![
        Value::UInt(version),
        Value::Array(entries),
    ]))
    .map_err(|err| format!("encode_canonical failed: {err:?}"))?;
    Ok(bytes)
}

fn entry_value(from: ContentId, to: ContentId, plan_hash: [u8; 32], blob: [u8; 32]) -> Value {
    Value::Array(vec![
        Value::Bytes(Id::Content(from).to_bytes()),
        Value::Bytes(Id::Content(to).to_bytes()),
        Value::Bytes(plan_hash.to_vec()),
        Value::Bytes(blob.to_vec()),
    ])
}

#[tokio::test]
async fn publish_rejects_backend_commit_hash_forgery_without_mutating_catalog()
-> Result<(), Box<dyn std::error::Error>> {
    let backend = MemBackend::default();
    backend.forge_commit_hash.store(true, Ordering::SeqCst);
    let mut catalog = LensCatalog::new();

    let res = catalog
        .publish(
            &backend,
            &schema_id(1)?,
            &schema_id(2)?,
            &rename_plan("a", "b")?,
        )
        .await;
    assert_eq!(res, Err(CatalogError::BackendMismatch));
    assert!(catalog.is_empty());
    assert_eq!(catalog.len(), 0);
    Ok(())
}

#[tokio::test]
async fn publish_rejects_self_schema_and_reverse_direction_without_writing_blobs()
-> Result<(), Box<dyn std::error::Error>> {
    let backend = MemBackend::default();
    let mut catalog = LensCatalog::new();
    let s1 = schema_id(1)?;
    let s2 = schema_id(2)?;

    // Self-schema edge is refused before any backend commit.
    let self_res = catalog
        .publish(&backend, &s1, &s1, &rename_plan("a", "b")?)
        .await;
    assert_eq!(self_res, Err(CatalogError::Graph(GraphError::SameSchema)));
    assert_eq!(backend.commit_calls.load(Ordering::SeqCst), 0);
    assert_eq!(backend.blob_count(), 0);

    // Publish valid s1 -> s2.
    let ok = catalog
        .publish(&backend, &s1, &s2, &rename_plan("a", "b")?)
        .await;
    assert!(ok.is_ok());
    let blobs_after_first = backend.blob_count();

    // Reverse direction s2 -> s1 is refused without committing a new blob.
    let rev_res = catalog
        .publish(&backend, &s2, &s1, &rename_plan("b", "a")?)
        .await;
    assert_eq!(rev_res, Err(CatalogError::Graph(GraphError::Conflict)));
    assert_eq!(backend.blob_count(), blobs_after_first);

    // Conflicting different plan for s1 -> s2 is also refused without committing.
    let conflict_res = catalog
        .publish(&backend, &s1, &s2, &rename_plan("a", "c")?)
        .await;
    assert_eq!(conflict_res, Err(CatalogError::Graph(GraphError::Conflict)));
    assert_eq!(backend.blob_count(), blobs_after_first);
    assert_eq!(catalog.len(), 1);
    Ok(())
}

#[tokio::test]
async fn publish_idempotent_replay_preserves_canonical_encoding()
-> Result<(), Box<dyn std::error::Error>> {
    let backend = MemBackend::default();
    let s1 = schema_id(1)?;
    let s2 = schema_id(2)?;
    let s3 = schema_id(3)?;
    let p12 = rename_plan("a", "b")?;
    let p23 = rename_plan("b", "c")?;

    let mut cat_a = LensCatalog::new();
    assert!(cat_a.publish(&backend, &s2, &s3, &p23).await.is_ok());
    assert!(cat_a.publish(&backend, &s1, &s2, &p12).await.is_ok());
    // Idempotent replay of an identical entry keeps the catalog unchanged.
    assert!(cat_a.publish(&backend, &s1, &s2, &p12).await.is_ok());

    let mut cat_b = LensCatalog::new();
    assert!(cat_b.publish(&backend, &s1, &s2, &p12).await.is_ok());
    assert!(cat_b.publish(&backend, &s2, &s3, &p23).await.is_ok());

    let bytes_a = cat_a.encode().map_err(|err| format!("encode A: {err:?}"))?;
    let bytes_b = cat_b.encode().map_err(|err| format!("encode B: {err:?}"))?;
    assert_eq!(bytes_a, bytes_b);
    assert_eq!(cat_a.len(), 2);
    Ok(())
}

#[test]
fn decode_rejects_duplicate_reverse_and_self_schema_entries()
-> Result<(), Box<dyn std::error::Error>> {
    let s1 = schema_id(1)?;
    let s2 = schema_id(2)?;
    let h1 = [0x11; 32];
    let b1 = [0x22; 32];

    let self_bytes = encode_raw_catalog(CATALOG_VERSION, vec![entry_value(s1, s1, h1, b1)])?;
    assert_eq!(
        LensCatalog::decode(&self_bytes),
        Err(CatalogError::Graph(GraphError::SameSchema))
    );

    let dup_bytes = encode_raw_catalog(
        CATALOG_VERSION,
        vec![entry_value(s1, s2, h1, b1), entry_value(s1, s2, h1, b1)],
    )?;
    assert_eq!(
        LensCatalog::decode(&dup_bytes),
        Err(CatalogError::Graph(GraphError::Conflict))
    );

    let rev_bytes = encode_raw_catalog(
        CATALOG_VERSION,
        vec![
            entry_value(s1, s2, h1, b1),
            entry_value(s2, s1, [0x33; 32], [0x44; 32]),
        ],
    )?;
    assert_eq!(
        LensCatalog::decode(&rev_bytes),
        Err(CatalogError::Graph(GraphError::Conflict))
    );
    Ok(())
}

#[test]
fn decode_rejects_malformed_ids_digests_versions_and_trailing_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    let s1 = schema_id(1)?;
    let s2 = schema_id(2)?;

    // Wrong versions (0 and CATALOG_VERSION + 1).
    let v0 = encode_raw_catalog(0, vec![])?;
    assert_eq!(
        LensCatalog::decode(&v0),
        Err(CatalogError::Malformed("version"))
    );
    let v_future = encode_raw_catalog(CATALOG_VERSION + 1, vec![])?;
    assert_eq!(
        LensCatalog::decode(&v_future),
        Err(CatalogError::Malformed("version"))
    );

    // Truncated plan_hash (31 bytes).
    let short_digest = encode_raw_catalog(
        CATALOG_VERSION,
        vec![Value::Array(vec![
            Value::Bytes(Id::Content(s1).to_bytes()),
            Value::Bytes(Id::Content(s2).to_bytes()),
            Value::Bytes(vec![0x11; 31]),
            Value::Bytes(vec![0x22; 32]),
        ])],
    )?;
    assert_eq!(
        LensCatalog::decode(&short_digest),
        Err(CatalogError::Malformed("digest"))
    );

    // Malformed schema id bytes.
    let bad_id = encode_raw_catalog(
        CATALOG_VERSION,
        vec![Value::Array(vec![
            Value::Bytes(b"not-a-valid-id".to_vec()),
            Value::Bytes(Id::Content(s2).to_bytes()),
            Value::Bytes(vec![0x11; 32]),
            Value::Bytes(vec![0x22; 32]),
        ])],
    )?;
    assert_eq!(
        LensCatalog::decode(&bad_id),
        Err(CatalogError::Malformed("schema id"))
    );

    // Valid empty catalog with trailing garbage byte rejected.
    let mut empty_with_trailing = LensCatalog::new()
        .encode()
        .map_err(|err| format!("encode empty: {err:?}"))?;
    empty_with_trailing.push(0x00);
    assert_eq!(
        LensCatalog::decode(&empty_with_trailing),
        Err(CatalogError::Malformed("cbor"))
    );
    Ok(())
}

#[tokio::test]
async fn load_graph_rejects_tampered_blob_missing_blob_and_backend_error()
-> Result<(), Box<dyn std::error::Error>> {
    let backend = MemBackend::default();
    let mut catalog = LensCatalog::new();
    let entry = catalog
        .publish(
            &backend,
            &schema_id(1)?,
            &schema_id(2)?,
            &rename_plan("a", "b")?,
        )
        .await
        .map_err(|err| format!("publish: {err:?}"))?;

    // Single-bit flip on read triggers BackendMismatch.
    backend.flip_first_bit_on_read.store(true, Ordering::SeqCst);
    assert_eq!(
        catalog.load_graph(&backend).await.err(),
        Some(CatalogError::BackendMismatch)
    );
    backend
        .flip_first_bit_on_read
        .store(false, Ordering::SeqCst);

    // Backend read error propagates as CatalogError::Backend.
    backend.fail_reads.store(true, Ordering::SeqCst);
    assert!(matches!(
        catalog.load_graph(&backend).await,
        Err(CatalogError::Backend(_))
    ));
    backend.fail_reads.store(false, Ordering::SeqCst);

    // Removing the blob triggers CatalogError::Missing(entry.blob).
    backend.remove_blob(&entry.blob);
    assert_eq!(
        catalog.load_graph(&backend).await.err(),
        Some(CatalogError::Missing(entry.blob))
    );
    Ok(())
}

#[tokio::test]
async fn load_graph_rejects_forged_plan_hash_binding_from_wire_catalog()
-> Result<(), Box<dyn std::error::Error>> {
    let backend = MemBackend::default();
    let mut catalog = LensCatalog::new();
    let s1 = schema_id(1)?;
    let s2 = schema_id(2)?;
    let _entry = catalog
        .publish(&backend, &s1, &s2, &rename_plan("a", "b")?)
        .await
        .map_err(|err| format!("publish: {err:?}"))?;

    // Swap plan_hash in canonical CBOR wire bytes while preserving valid blob digest.
    let encoded = catalog.encode().map_err(|err| format!("encode: {err:?}"))?;
    let Value::Array(mut top) =
        decode_canonical(&encoded).map_err(|err| format!("decode_canonical: {err:?}"))?
    else {
        return Err("expected top-level CBOR array".into());
    };
    if let Some(Value::Array(items)) = top.get_mut(1)
        && let Some(Value::Array(fields)) = items.first_mut()
        && let Some(plan_hash_slot) = fields.get_mut(2)
    {
        *plan_hash_slot = Value::Bytes(rename_plan("a", "forged")?.plan_hash().to_vec());
    }
    let forged_bytes =
        encode_canonical(&Value::Array(top)).map_err(|err| format!("encode forged: {err:?}"))?;
    let forged_catalog =
        LensCatalog::decode(&forged_bytes).map_err(|err| format!("decode forged: {err:?}"))?;

    assert_eq!(
        forged_catalog.load_graph(&backend).await.err(),
        Some(CatalogError::Blob(BlobError::WrongName))
    );
    Ok(())
}

#[tokio::test]
async fn offline_round_trip_rebuilds_multi_hop_translation_graph()
-> Result<(), Box<dyn std::error::Error>> {
    let backend = MemBackend::default();
    let s1 = schema_id(1)?;
    let s2 = schema_id(2)?;
    let s3 = schema_id(3)?;
    let s4 = schema_id(4)?;

    let mut catalog = LensCatalog::new();
    assert!(
        catalog
            .publish(&backend, &s3, &s4, &rename_plan("c", "d")?)
            .await
            .is_ok()
    );
    assert!(
        catalog
            .publish(&backend, &s1, &s2, &rename_plan("a", "b")?)
            .await
            .is_ok()
    );
    assert!(
        catalog
            .publish(&backend, &s2, &s3, &rename_plan("b", "c")?)
            .await
            .is_ok()
    );

    let wire = catalog.encode().map_err(|err| format!("encode: {err:?}"))?;
    let decoded = LensCatalog::decode(&wire).map_err(|err| format!("decode: {err:?}"))?;
    assert_eq!(decoded, catalog);
    assert_eq!(decoded.entries().count(), 3);

    let graph = decoded
        .load_graph(&backend)
        .await
        .map_err(|err| format!("load_graph: {err:?}"))?;
    assert_eq!(
        graph.translate(&s1, &s4, &json!({"a": 42})),
        Ok(json!({"d": 42}))
    );
    Ok(())
}
