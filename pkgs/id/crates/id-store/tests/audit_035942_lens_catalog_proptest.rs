//! Property-based tests for `id_store::lens_catalog` (`LensCatalog` canonical
//! CBOR round-trip, conflict/self-edge rejection, and `BlobBackend` integrity).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use futures_lite::future::block_on;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::schema_lens::{RenameLens, SchemaPlan, SchemaStep};
use id_core::schema_lens_graph::GraphError;
use id_store::content_store::BlobBackend;
use id_store::lens_catalog::{CATALOG_VERSION, CatalogError, LensCatalog};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MemBlobBackend {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
    tamper_read: bool,
    corrupt_commit_hash: bool,
}

impl BlobBackend for MemBlobBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        Ok(guard.contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        let held = guard.get(hash.as_bytes()).cloned();
        Ok(held.map(|mut bytes| {
            if self.tamper_read {
                bytes.push(b'X');
            }
            bytes
        }))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        let mut guard = self
            .blobs
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex poisoned"))?;
        guard.insert(*hash.as_bytes(), bytes);
        if self.corrupt_commit_hash {
            let mut wrong = *hash.as_bytes();
            wrong[0] ^= 0xff;
            Ok(Hash::from_bytes(wrong))
        } else {
            Ok(hash)
        }
    }
}

fn schema_id(n: u16) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(HashProfile::RawBlake3_256, format!("schema-{n}").as_bytes())
        .map_err(|e| TestCaseError::fail(format!("ContentId failed: {e}")))
}

fn rename_plan(idx: usize) -> Result<SchemaPlan, TestCaseError> {
    let from = format!("f{idx}");
    let to = format!("t{idx}");
    let lens = RenameLens::new(&from, &to)
        .map_err(|e| TestCaseError::fail(format!("RenameLens failed: {e:?}")))?;
    SchemaPlan::new(vec![SchemaStep::Rename(lens)])
        .map_err(|e| TestCaseError::fail(format!("SchemaPlan failed: {e:?}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Publishing arbitrary non-conflicting directed schema pairs must produce a
    /// canonical CBOR encoding that round-trips identically and rebuilds a
    /// verified `LensGraph`.
    #[test]
    fn prop_catalog_canonical_encode_decode_and_load_graph(
        edges in proptest::collection::vec((0_u16..16, 0_u16..16), 1..=12),
    ) {
        let backend = MemBlobBackend::default();
        let mut catalog = LensCatalog::new();
        let mut used_unordered: BTreeSet<(u16, u16)> = BTreeSet::new();
        let mut admitted = 0_usize;

        for (idx, (a, b)) in edges.into_iter().enumerate() {
            if a == b {
                continue;
            }
            let unordered = if a < b { (a, b) } else { (b, a) };
            if !used_unordered.insert(unordered) {
                continue;
            }
            let from = schema_id(a)?;
            let to = schema_id(b)?;
            let plan = rename_plan(idx)?;
            let res = block_on(catalog.publish(&backend, &from, &to, &plan));
            prop_assert!(res.is_ok());
            admitted += 1;
        }

        prop_assert_eq!(catalog.len(), admitted);
        prop_assert_eq!(catalog.is_empty(), admitted == 0);

        let Ok(encoded) = catalog.encode() else {
            return Err(TestCaseError::fail("encode failed"));
        };
        let Ok(decoded) = LensCatalog::decode(&encoded) else {
            return Err(TestCaseError::fail("decode failed"));
        };
        prop_assert_eq!(&decoded, &catalog);

        let Ok(reencoded) = decoded.encode() else {
            return Err(TestCaseError::fail("re-encode failed"));
        };
        prop_assert_eq!(reencoded, encoded);

        let graph_res = block_on(decoded.load_graph(&backend));
        prop_assert!(graph_res.is_ok());
    }

    /// `LensCatalog::publish` must reject self-edges (`SameSchema`), reverse-pair
    /// conflicts (`Conflict`), different plans for the same pair (`Conflict`),
    /// and backend commit hash mismatches (`BackendMismatch`) without mutating
    /// catalog state; `load_graph` must reject tampered blobs (`BackendMismatch`).
    #[test]
    fn prop_catalog_rejects_conflicts_self_edges_and_tampering(
        a in 0_u16..100,
        delta in 1_u16..50,
    ) {
        let b = a.wrapping_add(delta);
        let from = schema_id(a)?;
        let to = schema_id(b)?;
        let plan1 = rename_plan(1)?;
        let plan2 = rename_plan(2)?;

        let backend = MemBlobBackend::default();
        let mut catalog = LensCatalog::new();

        // Self-edge refused.
        let self_res = block_on(catalog.publish(&backend, &from, &from, &plan1));
        prop_assert!(matches!(self_res, Err(CatalogError::Graph(GraphError::SameSchema))));
        prop_assert!(catalog.is_empty());

        // Backend commit hash mismatch refused without mutating catalog.
        let bad_commit_backend = MemBlobBackend {
            corrupt_commit_hash: true,
            ..MemBlobBackend::default()
        };
        let bad_res = block_on(catalog.publish(&bad_commit_backend, &from, &to, &plan1));
        prop_assert!(matches!(bad_res, Err(CatalogError::BackendMismatch)));
        prop_assert!(catalog.is_empty());

        // Valid publish succeeds; identical re-publish is idempotent.
        prop_assert!(block_on(catalog.publish(&backend, &from, &to, &plan1)).is_ok());
        prop_assert!(block_on(catalog.publish(&backend, &from, &to, &plan1)).is_ok());
        prop_assert_eq!(catalog.len(), 1);

        // Different plan for same pair or reverse direction rejected.
        let diff_res = block_on(catalog.publish(&backend, &from, &to, &plan2));
        prop_assert!(matches!(diff_res, Err(CatalogError::Graph(GraphError::Conflict))));
        let rev_res = block_on(catalog.publish(&backend, &to, &from, &plan2));
        prop_assert!(matches!(rev_res, Err(CatalogError::Graph(GraphError::Conflict))));

        // Tampered read rejected by load_graph.
        let tampered_backend = MemBlobBackend {
            blobs: Mutex::new(
                backend
                    .blobs
                    .lock()
                    .map_err(|_| TestCaseError::fail("lock poisoned"))?
                    .clone(),
            ),
            tamper_read: true,
            corrupt_commit_hash: false,
        };
        let tampered_res = block_on(catalog.load_graph(&tampered_backend));
        prop_assert!(matches!(tampered_res, Err(CatalogError::BackendMismatch)));
    }

    /// `LensCatalog::decode` must never panic on arbitrary byte sequences.
    #[test]
    fn prop_decode_never_panics_on_arbitrary_bytes(
        bytes in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let _ = LensCatalog::decode(&bytes);
        prop_assert_eq!(CATALOG_VERSION, 1);
    }
}
