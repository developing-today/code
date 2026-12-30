//! Host-side Rust integration tests for `id_import_atproto::apply` (`MemoryRecordStore`).
//! Operates above the Wasm32 guest ABI (`pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::apply::{MemoryRecordStore, RecordStore, StoredRecord, value_to_json};
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;

fn make_record(rkey: &str, text: &str) -> StoredRecord {
    let value = Value::Map(vec![("text".to_string(), Value::Text(text.to_string()))]);
    let bytes = value.encode_canonical().unwrap();
    let cid = Cid::for_bytes(&bytes);
    StoredRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: rkey.to_string(),
        cid,
        bytes,
        value,
    }
}

#[test]
fn memory_store_put_get_list_and_delete() {
    let mut store = MemoryRecordStore::new();
    let did = "did:plc:storeb87";
    let rec = make_record("r1", "hello");

    store.put_record(did, &rec).unwrap();
    let loaded = store
        .get_record(did, "app.bsky.feed.post", "r1")
        .unwrap()
        .unwrap();
    assert_eq!(loaded.cid, rec.cid);
    assert_eq!(store.list_records(did).unwrap().len(), 1);

    store
        .delete_record(did, "app.bsky.feed.post", "r1")
        .unwrap();
    assert!(
        store
            .get_record(did, "app.bsky.feed.post", "r1")
            .unwrap()
            .is_none()
    );
    assert!(store.list_records(did).unwrap().is_empty());
}

#[test]
fn memory_store_isolates_records_by_did() {
    let mut store = MemoryRecordStore::new();
    store
        .put_record("did:plc:one", &make_record("r1", "a"))
        .unwrap();
    store
        .put_record("did:plc:two", &make_record("r1", "b"))
        .unwrap();

    assert_eq!(store.list_records("did:plc:one").unwrap().len(), 1);
    assert_eq!(store.list_records("did:plc:two").unwrap().len(), 1);
    assert!(store.list_records("did:plc:three").unwrap().is_empty());
}

#[test]
fn value_to_json_converts_cbor_maps_and_links() {
    let cid = Cid::for_bytes(b"link-target");
    let value = Value::Map(vec![
        ("msg".to_string(), Value::Text("hi".to_string())),
        ("ref".to_string(), Value::Link(cid)),
    ]);
    let json = value_to_json(&value);
    assert_eq!(json["msg"], serde_json::json!("hi"));
    assert_eq!(json["ref"]["$link"], serde_json::json!(cid.to_string()));
}
