#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use id_import_atproto::apply::{RecordStore, StoredRecord};
use id_import_atproto::blobs::BlobStore;
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;
use id_import_atproto::manifest::ProvenanceManifest;
use id_import_atproto::store_file::FileRecordStore;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "id_import_atproto_b87_{}_{}_{}",
            std::process::id(),
            tag,
            n
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn file_store_record_put_get_list_and_delete() {
    let dir = TempDirGuard::new("records");
    let mut store = FileRecordStore::open(&dir.0).unwrap();
    assert_eq!(store.root(), dir.0.as_path());

    let did = "did:plc:fileb87";
    let value = Value::Map(vec![(
        "text".to_string(),
        Value::Text("on disk".to_string()),
    )]);
    let bytes = value.encode_canonical().unwrap();
    let rec = StoredRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "r1".to_string(),
        cid: Cid::for_bytes(&bytes),
        bytes,
        value,
    };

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
}

#[test]
fn file_store_saves_and_loads_manifest() {
    let dir = TempDirGuard::new("manifest");
    let store = FileRecordStore::open(&dir.0).unwrap();
    let did = "did:plc:manifestfileb87";
    assert!(store.load_manifest(did).unwrap().is_none());

    let manifest = ProvenanceManifest {
        did: did.to_string(),
        handle: Some("bob.example.com".to_string()),
        pds_endpoint: "https://pds.example.com".to_string(),
        repo_key: "did:key:zBob".to_string(),
        commit_cid: Cid::for_bytes(b"commit"),
        data_cid: Cid::for_bytes(b"data"),
        rev: "3k99".to_string(),
        records: Vec::new(),
    };
    store.save_manifest(&manifest).unwrap();
    let loaded = store.load_manifest(did).unwrap().unwrap();
    assert_eq!(loaded, manifest);
}

#[test]
fn file_store_blob_put_and_has_blob_roundtrip() {
    let dir = TempDirGuard::new("blobs");
    let mut store = FileRecordStore::open(&dir.0).unwrap();
    let did = "did:plc:blobfileb87";
    let payload = b"binary-blob-b87";
    let cid = Cid::for_blob_bytes(payload);

    assert!(store.get_blob(did, &cid).unwrap().is_none());
    store.put_blob(did, &cid, payload).unwrap();
    assert!(store.get_blob(did, &cid).unwrap().is_some());
}
