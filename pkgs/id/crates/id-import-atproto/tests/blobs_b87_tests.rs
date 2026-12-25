#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::apply::{MemoryRecordStore, RecordStore, StoredRecord};
use id_import_atproto::blobs::{blob_references, store_blob_references};
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;

fn blob_object(cid: Cid, mime: &str, size: i64) -> Value {
    Value::Map(vec![
        ("$type".to_string(), Value::Text("blob".to_string())),
        ("ref".to_string(), Value::Link(cid)),
        ("mimeType".to_string(), Value::Text(mime.to_string())),
        ("size".to_string(), Value::Int(size)),
    ])
}

#[test]
fn blob_references_extracts_nested_blob_metadata() {
    let cid = Cid::for_bytes(b"png-bytes");
    let value = Value::Map(vec![
        (
            "embed".to_string(),
            Value::Map(vec![(
                "image".to_string(),
                blob_object(cid, "image/png", 1024),
            )]),
        ),
        ("text".to_string(), Value::Text("with image".to_string())),
    ]);
    let bytes = value.encode_canonical().unwrap();
    let rec = StoredRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "r1".to_string(),
        cid: Cid::for_bytes(&bytes),
        bytes,
        value,
    };

    let refs = blob_references(&rec);
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].cid, cid);
    assert_eq!(refs[0].mime_type.as_deref(), Some("image/png"));
    assert_eq!(refs[0].size, Some(1024));
    assert_eq!(refs[0].path, vec!["embed".to_string(), "image".to_string()]);
}

#[test]
fn blob_references_is_empty_for_plain_text_record() {
    let value = Value::Map(vec![("text".to_string(), Value::Text("plain".to_string()))]);
    let bytes = value.encode_canonical().unwrap();
    let rec = StoredRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "r2".to_string(),
        cid: Cid::for_bytes(&bytes),
        bytes,
        value,
    };
    assert!(blob_references(&rec).is_empty());
}

#[test]
fn store_blob_references_aggregates_across_stored_records() {
    let mut store = MemoryRecordStore::new();
    let did = "did:plc:blobsb87";
    let c1 = Cid::for_bytes(b"blob-1");
    let c2 = Cid::for_bytes(b"blob-2");

    let value = Value::Map(vec![(
        "images".to_string(),
        Value::Array(vec![
            blob_object(c1, "image/jpeg", 512),
            blob_object(c2, "image/webp", 256),
        ]),
    )]);
    let bytes = value.encode_canonical().unwrap();
    let rec = StoredRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "multi".to_string(),
        cid: Cid::for_bytes(&bytes),
        bytes,
        value,
    };
    store.put_record(did, &rec).unwrap();

    let refs = store_blob_references(&store, did).unwrap();
    assert_eq!(refs.len(), 2);
    assert!(refs.iter().any(|r| r.cid == c1));
    assert!(refs.iter().any(|r| r.cid == c2));
}
