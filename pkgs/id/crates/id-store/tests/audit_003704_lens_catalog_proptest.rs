#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for [`id_store::lens_catalog`] (audit run `003704`, Refs #4405, #20785).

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

#[derive(Debug, Default)]
struct MemBackend {
    blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
    tamper_read: bool,
    forge_commit_hash: bool,
}

impl MemBackend {
    fn blob_count(&self) -> usize {
        self.blobs.lock().unwrap().len()
    }

    fn snapshot(&self) -> BTreeMap<[u8; 32], Vec<u8>> {
        self.blobs.lock().unwrap().clone()
    }
}

impl BlobBackend for MemBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(self.blobs.lock().unwrap().contains_key(hash.as_bytes()))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        let held = self.blobs.lock().unwrap().get(hash.as_bytes()).cloned();
        Ok(held.map(|mut bytes| {
            if self.tamper_read {
                bytes.push(0xAA);
            }
            bytes
        }))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        let hash = Hash::new(&bytes);
        self.blobs.lock().unwrap().insert(*hash.as_bytes(), bytes);
        if self.forge_commit_hash {
            let mut forged = *hash.as_bytes();
            forged[0] ^= 0xFF;
            Ok(Hash::from_bytes(forged))
        } else {
            Ok(hash)
        }
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

fn schema_id(tag: u16) -> ContentId {
    ContentId::of_bytes(
        HashProfile::RawBlake3_256,
        format!("schema-{tag}").as_bytes(),
    )
    .unwrap()
}

fn rename_plan(from_field: &str, to_field: &str) -> SchemaPlan {
    SchemaPlan::new(vec![SchemaStep::Rename(
        RenameLens::new(from_field, to_field).unwrap(),
    )])
    .unwrap()
}

fn field_name_strategy() -> impl Strategy<Value = String> {
    "[a-z]{2,8}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_publish_encode_decode_canonical_and_order_independent(
        raw_pairs in prop::collection::vec(
            (1u16..30u16, 1u16..30u16, field_name_strategy(), field_name_strategy()),
            1..8,
        )
    ) {
        // Deduplicate into a conflict-free chain of distinct undirected schema pairs.
        let mut seen_undirected = std::collections::BTreeSet::new();
        let mut edges = Vec::new();
        for (a, b, f1, f2) in raw_pairs {
            if a == b || f1 == f2 {
                continue;
            }
            let norm = if a < b { (a, b) } else { (b, a) };
            if seen_undirected.insert(norm) {
                edges.push((schema_id(a), schema_id(b), rename_plan(&f1, &f2)));
            }
        }
        prop_assume!(!edges.is_empty());

        let backend_fwd = MemBackend::default();
        let backend_rev = MemBackend::default();

        let (cat_fwd, cat_rev) = block_on(async {
            let mut fwd = LensCatalog::new();
            for (from, to, plan) in &edges {
                fwd.publish(&backend_fwd, from, to, plan).await.unwrap();
            }
            let mut rev = LensCatalog::new();
            for (from, to, plan) in edges.iter().rev() {
                rev.publish(&backend_rev, from, to, plan).await.unwrap();
            }
            (fwd, rev)
        });

        prop_assert_eq!(cat_fwd.len(), edges.len());
        prop_assert!(!cat_fwd.is_empty());
        prop_assert_eq!(&cat_fwd, &cat_rev);

        let bytes_fwd = cat_fwd.encode().unwrap();
        let bytes_rev = cat_rev.encode().unwrap();
        prop_assert_eq!(&bytes_fwd, &bytes_rev);

        let decoded = LensCatalog::decode(&bytes_fwd).unwrap();
        prop_assert_eq!(&decoded, &cat_fwd);
        prop_assert_eq!(decoded.entries().count(), edges.len());

        // Rebuilding the graph from the canonical catalog succeeds on the populated backend.
        let loaded = block_on(decoded.load_graph(&backend_fwd));
        prop_assert!(loaded.is_ok());
    }

    #[test]
    fn prop_self_schema_reverse_pair_and_conflict_store_nothing(
        a in 1u16..100u16,
        b in 1u16..100u16,
        f1 in field_name_strategy(),
        f2 in field_name_strategy(),
        f3 in field_name_strategy(),
    ) {
        prop_assume!(a != b && f1 != f2 && f1 != f3 && f2 != f3);
        let sa = schema_id(a);
        let sb = schema_id(b);
        let plan1 = rename_plan(&f1, &f2);
        let plan2 = rename_plan(&f1, &f3);

        let backend = MemBackend::default();
        block_on(async {
            let mut catalog = LensCatalog::new();

            // Self-schema publish is refused before touching the backend.
            let self_res = catalog.publish(&backend, &sa, &sa, &plan1).await;
            assert_eq!(self_res, Err(CatalogError::Graph(GraphError::SameSchema)));
            assert_eq!(backend.blob_count(), 0);
            assert!(catalog.is_empty());

            // Valid publish succeeds and stores one blob.
            let entry = catalog.publish(&backend, &sa, &sb, &plan1).await.unwrap();
            let count_after_first = backend.blob_count();
            assert_eq!(catalog.len(), 1);

            // Idempotent re-publish of the same plan is accepted.
            let again = catalog.publish(&backend, &sa, &sb, &plan1).await.unwrap();
            assert_eq!(again, entry);
            assert_eq!(catalog.len(), 1);

            // Conflicting plan for the same pair is refused without storing a new blob.
            let conflict_same = catalog.publish(&backend, &sa, &sb, &plan2).await;
            assert_eq!(conflict_same, Err(CatalogError::Graph(GraphError::Conflict)));
            assert_eq!(backend.blob_count(), count_after_first);

            // Reverse-direction plan for the same pair is also refused without storing.
            let conflict_rev = catalog.publish(&backend, &sb, &sa, &plan2).await;
            assert_eq!(conflict_rev, Err(CatalogError::Graph(GraphError::Conflict)));
            assert_eq!(backend.blob_count(), count_after_first);
        });
    }

    #[test]
    fn prop_tampered_missing_and_forged_backends_are_refused(
        a in 1u16..100u16,
        b in 1u16..100u16,
        f1 in field_name_strategy(),
        f2 in field_name_strategy(),
    ) {
        prop_assume!(a != b && f1 != f2);
        let sa = schema_id(a);
        let sb = schema_id(b);
        let plan = rename_plan(&f1, &f2);

        let good_backend = MemBackend::default();
        let entry = block_on(async {
            let mut cat = LensCatalog::new();
            let entry = cat.publish(&good_backend, &sa, &sb, &plan).await.unwrap();

            // Empty backend reports Missing(entry.blob).
            let empty_backend = MemBackend::default();
            assert_eq!(
                cat.load_graph(&empty_backend).await.err(),
                Some(CatalogError::Missing(entry.blob))
            );

            // Tampering backend reports BackendMismatch.
            let tamper_backend = MemBackend {
                blobs: Mutex::new(good_backend.snapshot()),
                tamper_read: true,
                forge_commit_hash: false,
            };
            assert_eq!(
                cat.load_graph(&tamper_backend).await.err(),
                Some(CatalogError::BackendMismatch)
            );

            // Forged commit hash is refused during publish and does not admit the entry.
            let forged_backend = MemBackend {
                blobs: Mutex::new(BTreeMap::new()),
                tamper_read: false,
                forge_commit_hash: true,
            };
            let mut cat2 = LensCatalog::new();
            assert_eq!(
                cat2.publish(&forged_backend, &sa, &sb, &plan).await,
                Err(CatalogError::BackendMismatch)
            );
            assert!(cat2.is_empty());

            entry
        });
        prop_assert_eq!(entry.from, sa);
        prop_assert_eq!(entry.to, sb);
    }

    #[test]
    fn prop_non_canonical_version_or_order_cbor_is_rejected(
        bad_version in 0u64..100u64,
        f1 in field_name_strategy(),
        f2 in field_name_strategy(),
    ) {
        prop_assume!(bad_version != CATALOG_VERSION && f1 != f2);
        let backend = MemBackend::default();
        let bytes = block_on(async {
            let mut cat = LensCatalog::new();
            cat.publish(&backend, &schema_id(1), &schema_id(2), &rename_plan(&f1, &f2))
                .await
                .unwrap();
            cat.publish(&backend, &schema_id(3), &schema_id(4), &rename_plan(&f1, &f2))
                .await
                .unwrap();
            cat.encode().unwrap()
        });

        let Value::Array(mut top) = decode_canonical(&bytes).unwrap() else {
            panic!("encoded catalog must be a CBOR array");
        };

        // Reversing the 2 entries breaks canonical ordering.
        let mut unsorted_top = top.clone();
        if let Value::Array(entries) = &mut unsorted_top[1] {
            entries.reverse();
        }
        let unsorted_bytes = encode_canonical(&Value::Array(unsorted_top)).unwrap();
        prop_assert_eq!(
            LensCatalog::decode(&unsorted_bytes),
            Err(CatalogError::Malformed("not canonical"))
        );

        // Wrong version is rejected.
        top[0] = Value::UInt(bad_version);
        let wrong_ver = encode_canonical(&Value::Array(top)).unwrap();
        prop_assert_eq!(
            LensCatalog::decode(&wrong_ver),
            Err(CatalogError::Malformed("version"))
        );
    }
}
