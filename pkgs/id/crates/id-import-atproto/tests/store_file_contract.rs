#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{SystemTime, UNIX_EPOCH};

use id_import_atproto::apply::{RecordStore, StoredRecord};
use id_import_atproto::blobs::BlobStore;
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;
use id_import_atproto::manifest::ProvenanceManifest;
use id_import_atproto::store_file::FileRecordStore;

#[test]
fn file_record_store_persists_records_blobs_and_manifests() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("id-atproto-store-contract-{nanos}"));
    let mut store = FileRecordStore::open(&root).unwrap();
    assert_eq!(store.root(), root.as_path());

    let did = "did:plc:filecontract1";
    let val = Value::Map(vec![(
        "text".to_owned(),
        Value::Text("persisted".to_owned()),
    )]);
    let bytes = val.encode_canonical().unwrap();
    let cid = Cid::for_bytes(&bytes);
    let rec = StoredRecord {
        collection: "app.bsky.feed.post".to_owned(),
        rkey: "r1".to_owned(),
        cid,
        bytes,
        value: val,
    };

    store.put_record(did, &rec).unwrap();
    let fetched = store
        .get_record(did, "app.bsky.feed.post", "r1")
        .unwrap()
        .unwrap();
    assert_eq!(fetched.cid, cid);
    assert_eq!(store.list_records(did).unwrap().len(), 1);

    let blob_bytes = b"blob-content-123";
    let blob_cid = Cid::for_bytes(blob_bytes);
    store.put_blob(did, &blob_cid, blob_bytes).unwrap();
    assert_eq!(
        store.get_blob(did, &blob_cid).unwrap().as_deref(),
        Some(blob_bytes.as_slice())
    );

    let manifest = ProvenanceManifest {
        did: did.to_owned(),
        handle: None,
        pds_endpoint: "https://pds.example".to_owned(),
        repo_key: "did:key:zQ3sh".to_owned(),
        commit_cid: cid,
        data_cid: cid,
        rev: "3k1".to_owned(),
        records: Vec::new(),
    };
    store.save_manifest(&manifest).unwrap();
    let loaded = store.load_manifest(did).unwrap().unwrap();
    assert_eq!(loaded.rev, "3k1");

    store
        .delete_record(did, "app.bsky.feed.post", "r1")
        .unwrap();
    assert!(store.list_records(did).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}
