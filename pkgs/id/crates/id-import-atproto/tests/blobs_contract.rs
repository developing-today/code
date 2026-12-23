#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::apply::{MemoryRecordStore, RecordStore, StoredRecord};
use id_import_atproto::blobs::{blob_references, store_blob_references};
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;

#[test]
fn blob_references_finds_nested_blob_objects_in_record_and_store() {
    let blob_cid = Cid::for_bytes(b"fake-png-bytes");
    let blob_obj = Value::Map(vec![
        ("$type".to_owned(), Value::Text("blob".to_owned())),
        ("ref".to_owned(), Value::Link(blob_cid)),
        ("mimeType".to_owned(), Value::Text("image/png".to_owned())),
        ("size".to_owned(), Value::Int(14)),
    ]);
    let record_val = Value::Map(vec![
        ("avatar".to_owned(), blob_obj),
        ("displayName".to_owned(), Value::Text("Alice".to_owned())),
    ]);
    let bytes = record_val.encode_canonical().unwrap();
    let rec = StoredRecord {
        collection: "app.bsky.actor.profile".to_owned(),
        rkey: "self".to_owned(),
        cid: Cid::for_bytes(&bytes),
        bytes,
        value: record_val,
    };

    let refs = blob_references(&rec);
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].cid, blob_cid);
    assert_eq!(refs[0].mime_type.as_deref(), Some("image/png"));
    assert_eq!(refs[0].size, Some(14));
    assert_eq!(refs[0].path, vec!["avatar".to_owned()]);

    let mut store = MemoryRecordStore::new();
    store.put_record("did:plc:alice", &rec).unwrap();
    let store_refs = store_blob_references(&store, "did:plc:alice").unwrap();
    assert_eq!(store_refs.len(), 1);
    assert_eq!(store_refs[0].cid, blob_cid);
}
