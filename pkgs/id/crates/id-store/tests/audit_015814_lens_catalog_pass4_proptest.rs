//! Pass-4 property-based audit tests for `id_store::lens_catalog`.
//!
//! Covers:
//! - Canonical CBOR `encode()` / `decode()` round-trip stability and insertion-order
//!   invariance across arbitrary non-overlapping schema-pair chains.
//! - Fail-closed rejection of self-loops (`GraphError::SameSchema`), reverse-pair
//!   conflicts (`GraphError::Conflict`), and non-canonical/corrupted CBOR payloads.
//! - Refused `publish` writes zero blobs to the backend, and `load_graph` detects
//!   missing blobs (`CatalogError::Missing`) and tampered bytes (`CatalogError::BackendMismatch`).
//!
//! Refs #22021, #23177.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;
use std::sync::Mutex;

use id_core::id_shape::{ContentId, HashProfile};
use id_core::schema_lens::{RenameLens, SchemaPlan, SchemaStep};
use id_core::schema_lens_graph::GraphError;
use id_store::content_store::BlobBackend;
use id_store::lens_catalog::{CATALOG_VERSION, CatalogError, LensCatalog, MAX_ENTRIES};
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MemBackend {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
    tamper: bool,
}

impl BlobBackend for MemBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self.blobs.lock().unwrap().contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let held = self.blobs.lock().unwrap().get(hash.as_bytes()).cloned();
        Ok(held.map(|mut bytes| {
            if self.tamper {
                bytes.push(0xFF);
            }
            bytes
        }))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        self.blobs.lock().unwrap().insert(*hash.as_bytes(), bytes);
        Ok(hash)
    }
}

fn schema_id(n: u32) -> ContentId {
    ContentId::of_bytes(
        HashProfile::RawBlake3_256,
        format!("schema-v{n}").as_bytes(),
    )
    .unwrap()
}

fn rename_plan(from: &str, to: &str) -> SchemaPlan {
    SchemaPlan::new(vec![SchemaStep::Rename(RenameLens::new(from, to).unwrap())]).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn catalog_encode_decode_is_canonical_and_order_independent(
        chain_len in 1usize..=4usize,
        base_ver in 1u32..1_000u32,
    ) {
        prop_assert_eq!(CATALOG_VERSION, 1);
        prop_assert_eq!(MAX_ENTRIES, 4096);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async {
            let backend = MemBackend::default();
            let mut cat_fwd = LensCatalog::new();
            let mut cat_rev = LensCatalog::new();

            let pairs: Vec<(ContentId, ContentId, SchemaPlan)> = (0..chain_len)
                .map(|i| {
                    let v = base_ver + (i as u32);
                    (
                        schema_id(v),
                        schema_id(v + 1),
                        rename_plan(&format!("f{i}"), &format!("f{}", i + 1)),
                    )
                })
                .collect();

            for (from, to, plan) in &pairs {
                cat_fwd.publish(&backend, from, to, plan).await.unwrap();
            }
            for (from, to, plan) in pairs.iter().rev() {
                cat_rev.publish(&backend, from, to, plan).await.unwrap();
            }

            let bytes_fwd = cat_fwd.encode().unwrap();
            let bytes_rev = cat_rev.encode().unwrap();
            prop_assert_eq!(bytes_fwd.clone(), bytes_rev);
            prop_assert_eq!(LensCatalog::decode(&bytes_fwd).unwrap(), cat_fwd.clone());
            prop_assert_eq!(cat_fwd.len(), chain_len);

            // Re-publishing the exact same entry is idempotent.
            let (f0, t0, p0) = &pairs[0];
            cat_fwd.publish(&backend, f0, t0, p0).await.unwrap();
            prop_assert_eq!(cat_fwd.len(), chain_len);

            // Self-loop and reverse-pair publish must fail without adding blobs.
            let blob_count_before = backend.blobs.lock().unwrap().len();
            let self_err = cat_fwd
                .publish(&backend, f0, f0, &rename_plan("a", "b"))
                .await
                .unwrap_err();
            prop_assert_eq!(self_err, CatalogError::Graph(GraphError::SameSchema));

            let rev_err = cat_fwd
                .publish(&backend, t0, f0, &rename_plan("x", "y"))
                .await
                .unwrap_err();
            prop_assert_eq!(rev_err, CatalogError::Graph(GraphError::Conflict));
            prop_assert_eq!(backend.blobs.lock().unwrap().len(), blob_count_before);

            // Verified load_graph succeeds on clean backend.
            let _graph = cat_fwd.load_graph(&backend).await.unwrap();

            // Tampered backend triggers BackendMismatch.
            let tampered = MemBackend {
                blobs: Mutex::new(backend.blobs.lock().unwrap().clone()),
                tamper: true,
            };
            prop_assert_eq!(
                cat_fwd.load_graph(&tampered).await.unwrap_err(),
                CatalogError::BackendMismatch
            );

            // Empty backend triggers Missing.
            let empty_backend = MemBackend::default();
            prop_assert!(matches!(
                cat_fwd.load_graph(&empty_backend).await,
                Err(CatalogError::Missing(_))
            ));

            Ok(())
        })?;
    }

    #[test]
    fn decode_rejects_arbitrary_non_catalog_bytes(
        garbage in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        // Any valid empty catalog is exact canonical CBOR `[1, []]`; anything else must fail or
        // round-trip identically to its own encode().
        if let Ok(cat) = LensCatalog::decode(&garbage) {
            prop_assert_eq!(cat.encode().unwrap(), garbage);
        }
    }
}
