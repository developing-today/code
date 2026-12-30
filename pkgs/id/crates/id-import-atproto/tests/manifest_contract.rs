#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::cid::Cid;
use id_import_atproto::manifest::{ProvenanceManifest, ProvenanceRecord};

#[test]
fn manifest_diff_reports_added_updated_and_deleted_records() {
    let c_keep = Cid::for_bytes(b"keep");
    let c_old = Cid::for_bytes(b"old-v1");
    let c_new = Cid::for_bytes(b"new-v2");
    let c_del = Cid::for_bytes(b"to-delete");
    let c_add = Cid::for_bytes(b"added");

    let prev = ProvenanceManifest {
        did: "did:plc:alice".to_owned(),
        handle: Some("alice.example".to_owned()),
        pds_endpoint: "https://pds.example".to_owned(),
        repo_key: "did:key:zQ3sh".to_owned(),
        commit_cid: Cid::for_bytes(b"commit-1"),
        data_cid: Cid::for_bytes(b"data-1"),
        rev: "3k1".to_owned(),
        records: vec![
            ProvenanceRecord {
                collection: "app.bsky.feed.post".to_owned(),
                rkey: "keep".to_owned(),
                cid: c_keep,
                deleted: false,
            },
            ProvenanceRecord {
                collection: "app.bsky.feed.post".to_owned(),
                rkey: "upd".to_owned(),
                cid: c_old,
                deleted: false,
            },
            ProvenanceRecord {
                collection: "app.bsky.feed.post".to_owned(),
                rkey: "del".to_owned(),
                cid: c_del,
                deleted: false,
            },
        ],
    };

    let next = ProvenanceManifest {
        commit_cid: Cid::for_bytes(b"commit-2"),
        data_cid: Cid::for_bytes(b"data-2"),
        rev: "3k2".to_owned(),
        records: vec![
            ProvenanceRecord {
                collection: "app.bsky.feed.post".to_owned(),
                rkey: "keep".to_owned(),
                cid: c_keep,
                deleted: false,
            },
            ProvenanceRecord {
                collection: "app.bsky.feed.post".to_owned(),
                rkey: "upd".to_owned(),
                cid: c_new,
                deleted: false,
            },
            ProvenanceRecord {
                collection: "app.bsky.feed.post".to_owned(),
                rkey: "add".to_owned(),
                cid: c_add,
                deleted: false,
            },
        ],
        ..prev.clone()
    };

    let diff = prev.diff(&next);
    assert_eq!(diff.len(), 3);
    assert!(
        diff.iter()
            .any(|r| r.rkey == "upd" && r.cid == c_new && !r.deleted)
    );
    assert!(
        diff.iter()
            .any(|r| r.rkey == "add" && r.cid == c_add && !r.deleted)
    );
    assert!(diff.iter().any(|r| r.rkey == "del" && r.deleted));
}
