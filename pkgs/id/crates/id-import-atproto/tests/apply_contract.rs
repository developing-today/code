#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::apply::{MemoryRecordStore, RecordStore, StoredRecord, value_to_json};
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;

#[test]
fn memory_record_store_isolates_records_by_did_and_supports_delete() {
    let mut store = MemoryRecordStore::new();
    let val = Value::Map(vec![("text".to_owned(), Value::Text("hello".to_owned()))]);
    let bytes = val.encode_canonical().unwrap();
    let cid = Cid::for_bytes(&bytes);
    let rec = StoredRecord {
        collection: "app.bsky.feed.post".to_owned(),
        rkey: "3k1".to_owned(),
        cid,
        bytes,
        value: val,
    };

    store.put_record("did:plc:alice", &rec).unwrap();
    assert!(
        store
            .get_record("did:plc:alice", "app.bsky.feed.post", "3k1")
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .get_record("did:plc:bob", "app.bsky.feed.post", "3k1")
            .unwrap()
            .is_none()
    );
    assert_eq!(store.list_records("did:plc:alice").unwrap().len(), 1);

    store
        .delete_record("did:plc:alice", "app.bsky.feed.post", "3k1")
        .unwrap();
    assert!(store.list_records("did:plc:alice").unwrap().is_empty());
}

#[test]
fn value_to_json_converts_scalars_and_cid_links() {
    let cid = Cid::for_bytes(b"blob-data");
    let val = Value::Map(vec![
        ("link".to_owned(), Value::Link(cid)),
        ("count".to_owned(), Value::Int(3)),
    ]);
    let json = value_to_json(&val);
    assert_eq!(json["count"], 3);
    assert_eq!(json["link"]["$link"], cid.to_string());
}
