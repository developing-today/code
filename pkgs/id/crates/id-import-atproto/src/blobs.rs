//! Blob references and blob fetching: what a stored record points
//! at, and the verified fetch of the bytes behind it (slices 3–4 of
//! #13787, answering the issue's open question 5 in two steps:
//! reference-only accounting first, then fetch-and-store).
//!
//! atproto records reference binary blobs through lexicon blob
//! objects: a map of the shape
//! `{ "$type": "blob", "ref": <CID link>, "mimeType": <text>, "size": <int> }`
//! (`mimeType` and `size` are present in records written by current
//! lexicons; both are optional here). A mirror that applies records
//! verbatim (slice 2) still needs to account for the blobs those
//! records reference — to report storage it does not hold, to plan a
//! fetch, or to honour a takedown of the blob rather than the record.
//!
//! This module enumerates those references from a stored record's
//! decoded value: every blob object anywhere in the value tree, with
//! the path to it (map keys, and array indices as decimal strings), its
//! CID, and the declared mime type / size when present. A bare CID link
//! that is not a blob object's `ref` (a record reference, an MST link
//! shape, …) is **not** a blob reference and is not reported; a
//! `$type: "blob"` map whose `ref` is missing or not a link is
//! malformed as a blob and is likewise skipped, so the output is
//! exactly the set of fetchable references.
//!
//! Fetching the bytes behind these CIDs is slice 4, in the second
//! half of this module: [`fetch_missing_blobs`] pulls every referenced
//! blob the store does not already hold through the injected transport
//! and verifies each one hashes to the CID that referenced it before
//! it is stored — a PDS serving wrong bytes is caught, never filed.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::apply::{RecordStore, StoredRecord};
use crate::cbor::Value;
use crate::cid::Cid;
use crate::error::{Error, Result};
use crate::pds::PdsClient;
use crate::resolve::{Fetcher, ResolvedIdentity};

/// One blob reference found inside a stored record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BlobReference {
    /// The collection of the record carrying the reference.
    pub collection: String,
    /// The rkey of the record carrying the reference.
    pub rkey: String,
    /// Path to the blob object within the record value: map keys, with
    /// array indices rendered as decimal strings. Empty when the record
    /// value is itself a blob object.
    pub path: Vec<String>,
    /// The referenced blob's CID.
    pub cid: Cid,
    /// The blob's declared mime type, when the blob object carries one.
    pub mime_type: Option<String>,
    /// The blob's declared size in bytes, when the blob object carries
    /// one.
    pub size: Option<i64>,
}

/// Every blob reference in one stored record, in document order
/// (depth-first, map entries in their stored order, array items in
/// index order).
#[must_use]
pub fn blob_references(record: &StoredRecord) -> Vec<BlobReference> {
    let mut out = Vec::new();
    let mut path = Vec::new();
    collect(&record.value, record, &mut path, &mut out);
    out
}

/// Every blob reference in every record a store holds for `did`,
/// ordered by (collection, rkey) and then document order within each
/// record (the store's own listing order).
///
/// # Errors
/// Returns [`crate::Error::Store`] if the store fails to list.
pub fn store_blob_references(store: &dyn RecordStore, did: &str) -> Result<Vec<BlobReference>> {
    let mut out = Vec::new();
    for record in store.list_records(did)? {
        out.extend(blob_references(&record));
    }
    Ok(out)
}

fn collect(
    value: &Value,
    record: &StoredRecord,
    path: &mut Vec<String>,
    out: &mut Vec<BlobReference>,
) {
    match value {
        Value::Map(entries) => {
            if let Some(reference) = as_blob_reference(entries, record, path) {
                out.push(reference);
                return;
            }
            for (key, item) in entries {
                path.push(key.clone());
                collect(item, record, path, out);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                path.push(index.to_string());
                collect(item, record, path, out);
                path.pop();
            }
        }
        _ => {}
    }
}

/// The blob-bytes boundary: where fetched blobs live, keyed by
/// `(did, cid)`. Implementations store exact bytes; the CID is the
/// content address, so a stored blob is self-describing.
pub trait BlobStore {
    /// Store `bytes` as the blob `cid` for `did`. Callers must have
    /// verified the bytes hash to `cid` ([`fetch_missing_blobs`] does);
    /// implementations may re-check.
    ///
    /// # Errors
    /// Returns [`Error::Blob`] on a backend failure.
    fn put_blob(&mut self, did: &str, cid: &Cid, bytes: &[u8]) -> Result<()>;

    /// The bytes stored for `(did, cid)`, if held.
    ///
    /// # Errors
    /// Returns [`Error::Blob`] on a backend failure.
    fn get_blob(&self, did: &str, cid: &Cid) -> Result<Option<Vec<u8>>>;
}

/// What one [`fetch_missing_blobs`] pass did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobFetchReport {
    /// Total blob references found in the DID's stored records.
    pub references: usize,
    /// Distinct blob CIDs among those references.
    pub unique_blobs: usize,
    /// Blobs fetched and stored by this pass.
    pub fetched: usize,
    /// Distinct blobs the store already held (not re-fetched).
    pub already_present: usize,
    /// The CIDs fetched by this pass, sorted.
    pub fetched_cids: Vec<Cid>,
}

/// Fetch every blob `identity`'s stored records reference that
/// `blob_store` does not already hold, from the account's PDS, through
/// the injected transport.
///
/// Each fetched blob is verified before it is stored: its bytes must
/// hash to the CID that referenced them. A blob that fails the check
/// aborts the pass with [`Error::Blob`] and is not stored (blobs
/// already fetched earlier in the pass stay stored — the pass is safe
/// to re-run, and re-running skips everything already held).
///
/// # Errors
/// Returns a transport error if the PDS fetch fails, [`Error::Blob`]
/// on a hash mismatch or blob-store failure, and [`Error::Store`] if
/// the record store cannot be listed.
pub fn fetch_missing_blobs(
    fetcher: &mut dyn Fetcher,
    identity: &ResolvedIdentity,
    records: &dyn RecordStore,
    blob_store: &mut dyn BlobStore,
) -> Result<BlobFetchReport> {
    let references = store_blob_references(records, &identity.did)?;
    let unique: BTreeSet<Cid> = references.iter().map(|r| r.cid).collect();
    let mut report = BlobFetchReport {
        references: references.len(),
        unique_blobs: unique.len(),
        fetched: 0,
        already_present: 0,
        fetched_cids: Vec::new(),
    };
    let mut client = PdsClient::new(fetcher, &identity.pds_endpoint);
    for cid in unique {
        if blob_store.get_blob(&identity.did, &cid)?.is_some() {
            report.already_present += 1;
            continue;
        }
        let bytes = client.get_blob(&identity.did, &cid)?;
        // Blob CIDs are raw (0x55) per the AT Protocol blob spec: verify
        // under the referencing CID's own codec, never as dag-cbor.
        if !cid.verify_bytes(&bytes) {
            let actual = Cid::for_bytes_as(cid.codec(), &bytes);
            return Err(Error::Blob(format!(
                "PDS served bytes hashing to {actual} for blob {cid}; not stored"
            )));
        }
        blob_store.put_blob(&identity.did, &cid, &bytes)?;
        report.fetched += 1;
        report.fetched_cids.push(cid);
    }
    Ok(report)
}

/// Interpret a map's entries as a lexicon blob object; `None` when the
/// map is not one (no `$type: "blob"`, or a `ref` that is not a CID
/// link).
fn as_blob_reference(
    entries: &[(String, Value)],
    record: &StoredRecord,
    path: &[String],
) -> Option<BlobReference> {
    let get = |name: &str| entries.iter().find(|(k, _)| k == name).map(|(_, v)| v);
    if get("$type") != Some(&Value::Text("blob".to_string())) {
        return None;
    }
    let cid = match get("ref") {
        Some(Value::Link(cid)) => *cid,
        _ => return None,
    };
    Some(BlobReference {
        collection: record.collection.clone(),
        rkey: record.rkey.clone(),
        path: path.to_vec(),
        cid,
        mime_type: match get("mimeType") {
            Some(Value::Text(text)) => Some(text.clone()),
            _ => None,
        },
        size: match get("size") {
            Some(Value::Int(n)) => Some(*n),
            _ => None,
        },
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::apply::MemoryRecordStore;
    use crate::did::DidDocument;

    fn blob(cid: Cid, mime: Option<&str>, size: Option<i64>) -> Value {
        let mut entries = vec![
            ("$type".to_string(), Value::Text("blob".to_string())),
            ("ref".to_string(), Value::Link(cid)),
        ];
        if let Some(mime) = mime {
            entries.push(("mimeType".to_string(), Value::Text(mime.to_string())));
        }
        if let Some(size) = size {
            entries.push(("size".to_string(), Value::Int(size)));
        }
        Value::Map(entries)
    }

    fn record(value: Value) -> StoredRecord {
        let bytes = value.encode_canonical().unwrap();
        StoredRecord {
            collection: "app.bsky.feed.post".to_string(),
            rkey: "3jzfcijpj2z2a".to_string(),
            cid: Cid::for_bytes(&bytes),
            bytes,
            value,
        }
    }

    /// Oracle: blob objects are found at any depth with their path,
    /// CID, mime type and size; a bare link and a `$type: "blob"` map
    /// without a link `ref` are not references.
    #[test]
    fn finds_blob_objects_and_only_blob_objects() {
        let image_a = Cid::for_blob_bytes(b"image a");
        let image_b = Cid::for_blob_bytes(b"image b");
        let value = Value::Map(vec![
            ("text".to_string(), Value::Text("hi".to_string())),
            // A record reference: a bare link, not a blob.
            ("reply".to_string(), Value::Link(Cid::for_bytes(b"parent"))),
            (
                "embed".to_string(),
                Value::Map(vec![(
                    "images".to_string(),
                    Value::Array(vec![
                        Value::Map(vec![(
                            "image".to_string(),
                            blob(image_a, Some("image/jpeg"), Some(1234)),
                        )]),
                        Value::Map(vec![("image".to_string(), blob(image_b, None, None))]),
                        // Malformed as a blob: no ref at all.
                        Value::Map(vec![("$type".to_string(), Value::Text("blob".to_string()))]),
                    ]),
                )]),
            ),
        ]);
        let refs = blob_references(&record(value));
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].cid, image_a);
        assert_eq!(
            refs[0].path,
            vec!["embed", "images", "0", "image"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        );
        assert_eq!(refs[0].mime_type.as_deref(), Some("image/jpeg"));
        assert_eq!(refs[0].size, Some(1234));
        assert_eq!(refs[0].collection, "app.bsky.feed.post");
        assert_eq!(refs[1].cid, image_b);
        assert_eq!(refs[1].mime_type, None);
        assert_eq!(refs[1].size, None);
    }

    /// Oracle: a record with no blob objects yields no references, and
    /// the store-wide enumeration covers every stored record for the
    /// DID in listing order.
    #[test]
    fn store_enumeration_covers_all_records() {
        let mut store = MemoryRecordStore::new();
        let plain = record(Value::Map(vec![(
            "text".to_string(),
            Value::Text("no blobs".to_string()),
        )]));
        store.put_record("did:plc:subject", &plain).unwrap();
        let mut with_blob = record(blob(
            Cid::for_blob_bytes(b"avatar"),
            Some("image/png"),
            None,
        ));
        with_blob.collection = "app.bsky.actor.profile".to_string();
        with_blob.rkey = "self".to_string();
        store.put_record("did:plc:subject", &with_blob).unwrap();

        assert!(blob_references(&plain).is_empty());
        let all = store_blob_references(&store, "did:plc:subject").unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].collection, "app.bsky.actor.profile");
        assert_eq!(all[0].path, Vec::<String>::new());
        assert!(
            store_blob_references(&store, "did:plc:other")
                .unwrap()
                .is_empty()
        );
    }

    #[derive(Default)]
    struct FakeFetcher {
        routes: BTreeMap<String, Vec<u8>>,
    }

    impl Fetcher for FakeFetcher {
        fn get(&mut self, url: &str) -> std::result::Result<Vec<u8>, String> {
            self.routes
                .get(url)
                .cloned()
                .ok_or_else(|| format!("no route for {url}"))
        }
    }

    #[derive(Default)]
    struct MemoryBlobStore {
        blobs: BTreeMap<(String, Cid), Vec<u8>>,
    }

    impl BlobStore for MemoryBlobStore {
        fn put_blob(&mut self, did: &str, cid: &Cid, bytes: &[u8]) -> Result<()> {
            self.blobs.insert((did.to_string(), *cid), bytes.to_vec());
            Ok(())
        }

        fn get_blob(&self, did: &str, cid: &Cid) -> Result<Option<Vec<u8>>> {
            Ok(self.blobs.get(&(did.to_string(), *cid)).cloned())
        }
    }

    fn fetch_identity() -> ResolvedIdentity {
        ResolvedIdentity {
            did: "did:plc:subject".to_string(),
            document: DidDocument {
                id: "did:plc:subject".to_string(),
                also_known_as: Vec::new(),
                verification_methods: Vec::new(),
                services: Vec::new(),
            },
            repo_key: crate::did::AtprotoKey::P256([0u8; 33]),
            pds_endpoint: "https://pds.example.com".to_string(),
        }
    }

    fn blob_url(cid: &Cid) -> String {
        format!(
            "https://pds.example.com/xrpc/com.atproto.sync.getBlob?did=did%3Aplc%3Asubject&cid={cid}"
        )
    }

    /// Oracle: a fetch pass dedupes references by CID, skips blobs the
    /// store already holds, fetches and stores the rest — and a second
    /// pass fetches nothing.
    #[test]
    fn fetch_missing_blobs_dedupes_skips_present_and_stores() {
        let bytes_a = b"blob a bytes".to_vec();
        let bytes_b = b"blob b bytes".to_vec();
        let cid_a = Cid::for_blob_bytes(&bytes_a);
        let cid_b = Cid::for_blob_bytes(&bytes_b);

        // One record referencing A twice and B once.
        let value = Value::Map(vec![
            ("one".to_string(), blob(cid_a, Some("image/png"), None)),
            ("two".to_string(), blob(cid_a, Some("image/png"), None)),
            ("three".to_string(), blob(cid_b, Some("image/png"), None)),
        ]);
        let mut records = MemoryRecordStore::new();
        records
            .put_record("did:plc:subject", &record(value))
            .unwrap();

        let mut blob_store = MemoryBlobStore::default();
        // B is already held.
        blob_store
            .put_blob("did:plc:subject", &cid_b, &bytes_b)
            .unwrap();

        let mut fetcher = FakeFetcher::default();
        fetcher.routes.insert(blob_url(&cid_a), bytes_a.clone());
        // No route for B: fetching it would error, proving it is skipped.

        let identity = fetch_identity();
        let report =
            fetch_missing_blobs(&mut fetcher, &identity, &records, &mut blob_store).unwrap();
        assert_eq!(report.references, 3);
        assert_eq!(report.unique_blobs, 2);
        assert_eq!(report.fetched, 1);
        assert_eq!(report.already_present, 1);
        assert_eq!(report.fetched_cids, vec![cid_a]);
        assert_eq!(
            blob_store.get_blob("did:plc:subject", &cid_a).unwrap(),
            Some(bytes_a)
        );

        let mut fetcher2 = FakeFetcher::default();
        let report2 =
            fetch_missing_blobs(&mut fetcher2, &identity, &records, &mut blob_store).unwrap();
        assert_eq!(report2.fetched, 0);
        assert_eq!(report2.already_present, 2);
    }

    /// Oracle: bytes that do not hash to the referencing CID are
    /// rejected and never stored.
    #[test]
    fn fetch_missing_blobs_rejects_bytes_that_do_not_hash_to_the_cid() {
        let cid_a = Cid::for_blob_bytes(b"the real blob");
        let value = Value::Map(vec![(
            "image".to_string(),
            blob(cid_a, Some("image/png"), None),
        )]);
        let mut records = MemoryRecordStore::new();
        records
            .put_record("did:plc:subject", &record(value))
            .unwrap();
        let mut blob_store = MemoryBlobStore::default();
        let mut fetcher = FakeFetcher::default();
        fetcher
            .routes
            .insert(blob_url(&cid_a), b"forged bytes".to_vec());
        let identity = fetch_identity();
        assert!(matches!(
            fetch_missing_blobs(&mut fetcher, &identity, &records, &mut blob_store),
            Err(Error::Blob(_))
        ));
        assert!(
            blob_store
                .get_blob("did:plc:subject", &cid_a)
                .unwrap()
                .is_none()
        );
    }
}
