//! Schema lens plans kept in the blob store, and the catalog that names
//! them (#22021, #23177).
//!
//! [`id_core::schema_lens_graph`] chains declared lens plans between
//! schema versions. This module stores those plans, and one small
//! catalog of which plan joins which pair of schemas, in any
//! [`BlobBackend`], so a hub or a peer can fetch them and build the same
//! [`LensGraph`]:
//!
//! - **Plans as blobs.** [`LensCatalog::publish`] commits a plan's v1 wire
//!   bytes and records both the blob hash and the plan's semantic
//!   `plan_hash`. The backend's reported hash must equal BLAKE3 of the
//!   bytes, or the publish is refused.
//! - **A canonical catalog.** [`LensCatalog::encode`] writes canonical
//!   CBOR, entries sorted by schema pair; [`LensCatalog::decode`] refuses
//!   any other spelling, a second entry for a pair in either direction,
//!   and an entry joining a schema to itself, so one catalog has one byte
//!   form and its own blob hash names it.
//! - **Verified loading.** [`LensCatalog::load_graph`] reads every plan
//!   back, refuses a blob that is missing, whose bytes do not hash to the
//!   name the catalog gave, or whose plan does not hash to the recorded
//!   `plan_hash`, and builds the graph. A backend is never trusted to
//!   return the right bytes.

use std::collections::BTreeMap;

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::id_shape::{ContentId, Id};
use id_core::schema_lens::{PlanWireError, SchemaPlan};
use id_core::schema_lens_graph::{BlobError, GraphError, LensGraph, plan_blob, plan_from_blob};
use iroh_blobs::Hash;

use crate::content_store::BlobBackend;

/// Catalog encoding version.
pub const CATALOG_VERSION: u64 = 1;
/// Most entries a catalog holds.
pub const MAX_ENTRIES: usize = 4096;

/// One declared plan: the pair it joins and where its bytes live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntry {
    /// The schema the plan reads.
    pub from: ContentId,
    /// The schema the plan writes.
    pub to: ContentId,
    /// The plan's semantic identity.
    pub plan_hash: [u8; 32],
    /// The BLAKE3 hash of the plan's wire bytes, its blob name.
    pub blob: [u8; 32],
}

/// Why a catalog step failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    /// The backend failed.
    Backend(String),
    /// The backend stored or returned bytes that do not hash to the
    /// expected name.
    BackendMismatch,
    /// A plan's blob is not in the backend.
    Missing([u8; 32]),
    /// A plan could not be encoded.
    Plan(PlanWireError),
    /// A stored plan was refused on decode.
    Blob(BlobError),
    /// The plans do not form one graph.
    Graph(GraphError),
    /// The catalog bytes are not one canonical v1 catalog.
    Malformed(&'static str),
}

/// Which plan joins which pair of schemas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LensCatalog {
    entries: BTreeMap<(Vec<u8>, Vec<u8>), CatalogEntry>,
}

fn id_bytes(id: &ContentId) -> Vec<u8> {
    Id::Content(*id).to_bytes()
}

impl LensCatalog {
    /// No entries.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The entries, sorted by schema pair.
    pub fn entries(&self) -> impl Iterator<Item = &CatalogEntry> {
        self.entries.values()
    }

    /// How many entries the catalog holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the catalog holds no entry.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn admit(&mut self, entry: CatalogEntry) -> Result<(), CatalogError> {
        let key = (id_bytes(&entry.from), id_bytes(&entry.to));
        if key.0 == key.1 {
            return Err(CatalogError::Graph(GraphError::SameSchema));
        }
        if self.entries.contains_key(&(key.1.clone(), key.0.clone())) {
            return Err(CatalogError::Graph(GraphError::Conflict));
        }
        if let Some(held) = self.entries.get(&key) {
            return if *held == entry {
                Ok(())
            } else {
                Err(CatalogError::Graph(GraphError::Conflict))
            };
        }
        if self.entries.len() >= MAX_ENTRIES {
            return Err(CatalogError::Malformed("too many entries"));
        }
        self.entries.insert(key, entry);
        Ok(())
    }

    /// Stores `plan` in `backend` and records it as the plan from `from`
    /// to `to`.
    ///
    /// # Errors
    ///
    /// [`CatalogError`] when the plan cannot be encoded, the backend fails
    /// or reports another hash, or the pair already has another plan.
    pub async fn publish<B: BlobBackend + Sync>(
        &mut self,
        backend: &B,
        from: &ContentId,
        to: &ContentId,
        plan: &SchemaPlan,
    ) -> Result<CatalogEntry, CatalogError> {
        let (plan_hash, bytes) = plan_blob(plan).map_err(CatalogError::Plan)?;
        let expected = Hash::new(&bytes);
        let entry = CatalogEntry {
            from: *from,
            to: *to,
            plan_hash,
            blob: *expected.as_bytes(),
        };
        // Check the pair before writing, so a refused publish stores nothing.
        self.clone().admit(entry)?;
        let stored = backend
            .commit(bytes)
            .await
            .map_err(|error| CatalogError::Backend(format!("{error:#}")))?;
        if stored != expected {
            return Err(CatalogError::BackendMismatch);
        }
        self.admit(entry)?;
        Ok(entry)
    }

    /// The catalog's canonical CBOR bytes.
    ///
    /// # Errors
    ///
    /// [`CatalogError::Malformed`] if encoding fails.
    pub fn encode(&self) -> Result<Vec<u8>, CatalogError> {
        let entries = self
            .entries
            .iter()
            .map(|((from, to), entry)| {
                Value::Array(vec![
                    Value::Bytes(from.clone()),
                    Value::Bytes(to.clone()),
                    Value::Bytes(entry.plan_hash.to_vec()),
                    Value::Bytes(entry.blob.to_vec()),
                ])
            })
            .collect();
        encode_canonical(&Value::Array(vec![
            Value::UInt(CATALOG_VERSION),
            Value::Array(entries),
        ]))
        .map_err(|_error| CatalogError::Malformed("encode"))
    }

    /// Reads a catalog from its canonical CBOR bytes.
    ///
    /// # Errors
    ///
    /// [`CatalogError::Malformed`] for any other spelling, version or
    /// shape, and [`CatalogError::Graph`] for a pair given twice or a
    /// schema joined to itself.
    pub fn decode(bytes: &[u8]) -> Result<Self, CatalogError> {
        let value = decode_canonical(bytes).map_err(|_error| CatalogError::Malformed("cbor"))?;
        let Value::Array(top) = value else {
            return Err(CatalogError::Malformed("not an array"));
        };
        let [Value::UInt(version), Value::Array(items)] = top.as_slice() else {
            return Err(CatalogError::Malformed("shape"));
        };
        if *version != CATALOG_VERSION {
            return Err(CatalogError::Malformed("version"));
        }
        if items.len() > MAX_ENTRIES {
            return Err(CatalogError::Malformed("too many entries"));
        }
        let mut catalog = Self::new();
        for item in items {
            let Value::Array(fields) = item else {
                return Err(CatalogError::Malformed("entry"));
            };
            let [
                Value::Bytes(from),
                Value::Bytes(to),
                Value::Bytes(plan_hash),
                Value::Bytes(blob),
            ] = fields.as_slice()
            else {
                return Err(CatalogError::Malformed("entry"));
            };
            let content = |raw: &[u8]| match Id::parse_bytes(raw) {
                Ok(Id::Content(id)) => Ok(id),
                _ => Err(CatalogError::Malformed("schema id")),
            };
            let digest = |raw: &[u8]| {
                <[u8; 32]>::try_from(raw).map_err(|_error| CatalogError::Malformed("digest"))
            };
            let before = catalog.len();
            catalog.admit(CatalogEntry {
                from: content(from)?,
                to: content(to)?,
                plan_hash: digest(plan_hash)?,
                blob: digest(blob)?,
            })?;
            if catalog.len() == before {
                return Err(CatalogError::Graph(GraphError::Conflict));
            }
        }
        // One catalog has one spelling: entries must already be sorted.
        if catalog.encode()? != bytes {
            return Err(CatalogError::Malformed("not canonical"));
        }
        Ok(catalog)
    }

    /// Reads every plan back from `backend`, verifies it and builds the
    /// graph.
    ///
    /// # Errors
    ///
    /// [`CatalogError`] for a missing blob, bytes that do not hash to the
    /// catalog's name for them, a plan that does not hash to its recorded
    /// `plan_hash`, or a backend failure.
    pub async fn load_graph<B: BlobBackend + Sync>(
        &self,
        backend: &B,
    ) -> Result<LensGraph, CatalogError> {
        let mut graph = LensGraph::new();
        for entry in self.entries.values() {
            let bytes = backend
                .read(Hash::from_bytes(entry.blob))
                .await
                .map_err(|error| CatalogError::Backend(format!("{error:#}")))?
                .ok_or(CatalogError::Missing(entry.blob))?;
            if *Hash::new(&bytes).as_bytes() != entry.blob {
                return Err(CatalogError::BackendMismatch);
            }
            let plan = plan_from_blob(&entry.plan_hash, &bytes).map_err(CatalogError::Blob)?;
            graph
                .insert(&entry.from, &entry.to, plan)
                .map_err(CatalogError::Graph)?;
        }
        Ok(graph)
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unused_async
)]
mod tests {
    use std::sync::Mutex;

    use id_core::id_shape::HashProfile;
    use id_core::schema_lens::{RenameLens, SchemaStep};
    use serde_json::json;

    use super::*;

    #[derive(Debug, Default)]
    struct Local {
        blobs: Mutex<BTreeMap<[u8; 32], Vec<u8>>>,
        tamper: bool,
    }

    impl BlobBackend for Local {
        async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
            Ok(self.blobs.lock().unwrap().contains_key(hash.as_bytes()))
        }

        async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
            let held = self.blobs.lock().unwrap().get(hash.as_bytes()).cloned();
            Ok(held.map(|mut bytes| {
                if self.tamper {
                    bytes.push(b' ');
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

    fn schema(n: u32) -> ContentId {
        ContentId::of_bytes(HashProfile::RawBlake3_256, format!("v{n}").as_bytes()).unwrap()
    }

    fn rename(from: &str, to: &str) -> SchemaPlan {
        SchemaPlan::new(vec![SchemaStep::Rename(RenameLens::new(from, to).unwrap())]).unwrap()
    }

    async fn published(backend: &Local) -> LensCatalog {
        let mut catalog = LensCatalog::new();
        catalog
            .publish(backend, &schema(2), &schema(3), &rename("label", "title"))
            .await
            .unwrap();
        catalog
            .publish(backend, &schema(1), &schema(2), &rename("name", "label"))
            .await
            .unwrap();
        catalog
    }

    #[tokio::test]
    async fn a_published_catalog_round_trips_and_rebuilds_the_graph() {
        let backend = Local::default();
        let catalog = published(&backend).await;
        let bytes = catalog.encode().unwrap();
        let read = LensCatalog::decode(&bytes).unwrap();
        assert_eq!(read, catalog);
        let graph = read.load_graph(&backend).await.unwrap();
        assert_eq!(
            graph.translate(&schema(1), &schema(3), &json!({"name":"Ada"})),
            Ok(json!({"title":"Ada"}))
        );
        assert_eq!(read.len(), 2);
    }

    #[tokio::test]
    async fn a_pair_keeps_one_plan_and_a_refused_publish_stores_nothing() {
        let backend = Local::default();
        let mut catalog = published(&backend).await;
        let before = backend.blobs.lock().unwrap().len();
        assert_eq!(
            catalog
                .publish(&backend, &schema(2), &schema(1), &rename("x", "y"))
                .await,
            Err(CatalogError::Graph(GraphError::Conflict))
        );
        assert_eq!(backend.blobs.lock().unwrap().len(), before);
        // The same plan again is accepted.
        assert!(
            catalog
                .publish(&backend, &schema(1), &schema(2), &rename("name", "label"))
                .await
                .is_ok()
        );
        assert_eq!(catalog.len(), 2);
    }

    #[tokio::test]
    async fn tampered_and_missing_blobs_are_refused_on_load() {
        let backend = Local::default();
        let catalog = published(&backend).await;
        let tampering = Local {
            blobs: Mutex::new(backend.blobs.lock().unwrap().clone()),
            tamper: true,
        };
        assert_eq!(
            catalog.load_graph(&tampering).await.err(),
            Some(CatalogError::BackendMismatch)
        );
        let empty = Local::default();
        assert!(matches!(
            catalog.load_graph(&empty).await,
            Err(CatalogError::Missing(_))
        ));
    }

    #[tokio::test]
    async fn a_catalog_whose_plan_hash_does_not_match_its_blob_is_refused() {
        let backend = Local::default();
        let mut catalog = LensCatalog::new();
        let entry = catalog
            .publish(&backend, &schema(1), &schema(2), &rename("a", "b"))
            .await
            .unwrap();
        let mut forged = LensCatalog::new();
        forged
            .admit(CatalogEntry {
                plan_hash: rename("a", "c").plan_hash(),
                ..entry
            })
            .unwrap();
        assert_eq!(
            forged.load_graph(&backend).await.err(),
            Some(CatalogError::Blob(BlobError::WrongName))
        );
    }

    #[tokio::test]
    async fn only_the_canonical_v1_spelling_decodes() {
        let backend = Local::default();
        let catalog = published(&backend).await;
        let bytes = catalog.encode().unwrap();
        let Value::Array(mut top) = decode_canonical(&bytes).unwrap() else {
            panic!("catalog is an array");
        };
        // Entries out of order.
        if let Value::Array(entries) = &mut top[1] {
            entries.reverse();
        }
        let unsorted = encode_canonical(&Value::Array(top.clone())).unwrap();
        assert_eq!(
            LensCatalog::decode(&unsorted),
            Err(CatalogError::Malformed("not canonical"))
        );
        top[0] = Value::UInt(2);
        let future = encode_canonical(&Value::Array(top)).unwrap();
        assert_eq!(
            LensCatalog::decode(&future),
            Err(CatalogError::Malformed("version"))
        );
        assert_eq!(
            LensCatalog::decode(b"\x00"),
            Err(CatalogError::Malformed("not an array"))
        );
    }
}
