//! Blob references: what a stored record points at, without fetching
//! it (slice 3 of #13787 — the reference-only first step for the
//! issue's open question 5, "blobs: reference-only, or fetch-and-store?").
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
//! Fetching the bytes behind these CIDs (`com.atproto.sync.getBlob`)
//! remains a named remainder on #13787; nothing here does I/O.

use serde::Serialize;

use crate::apply::{RecordStore, StoredRecord};
use crate::cbor::Value;
use crate::cid::Cid;
use crate::error::Result;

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
    use super::*;
    use crate::apply::MemoryRecordStore;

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
        let image_a = Cid::for_bytes(b"image a");
        let image_b = Cid::for_bytes(b"image b");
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
        let mut with_blob = record(blob(Cid::for_bytes(b"avatar"), Some("image/png"), None));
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
}
