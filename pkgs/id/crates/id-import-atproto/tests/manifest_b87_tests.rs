#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::cid::Cid;
use id_import_atproto::manifest::{ProvenanceManifest, ProvenanceRecord};

fn sample_manifest(rev: &str, records: Vec<ProvenanceRecord>) -> ProvenanceManifest {
    ProvenanceManifest {
        did: "did:plc:manifestb87".to_string(),
        handle: Some("alice.example.com".to_string()),
        pds_endpoint: "https://pds.example.com".to_string(),
        repo_key: "did:key:zExample".to_string(),
        commit_cid: Cid::for_bytes(rev.as_bytes()),
        data_cid: Cid::for_bytes(b"data-root"),
        rev: rev.to_string(),
        records,
    }
}

#[test]
fn manifest_json_roundtrip_preserves_all_fields() {
    let rec = ProvenanceRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "r1".to_string(),
        cid: Cid::for_bytes(b"rec-1"),
        deleted: false,
    };
    let manifest = sample_manifest("3k01", vec![rec]);

    let encoded = serde_json::to_string(&manifest).unwrap();
    let decoded: ProvenanceManifest = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, manifest);
}

#[test]
fn manifest_diff_detects_added_updated_and_deleted_records() {
    let r1_v1 = ProvenanceRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "r1".to_string(),
        cid: Cid::for_bytes(b"r1-v1"),
        deleted: false,
    };
    let r2 = ProvenanceRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "r2".to_string(),
        cid: Cid::for_bytes(b"r2-v1"),
        deleted: false,
    };
    let prev = sample_manifest("3k01", vec![r1_v1, r2.clone()]);

    let r1_v2 = ProvenanceRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "r1".to_string(),
        cid: Cid::for_bytes(b"r1-v2"),
        deleted: false,
    };
    let r3 = ProvenanceRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "r3".to_string(),
        cid: Cid::for_bytes(b"r3-v1"),
        deleted: false,
    };
    let next = sample_manifest("3k02", vec![r1_v2.clone(), r3.clone()]);

    let diff = prev.diff(&next);
    assert!(
        diff.iter()
            .any(|r| r.rkey == "r1" && !r.deleted && r.cid == r1_v2.cid)
    );
    assert!(
        diff.iter()
            .any(|r| r.rkey == "r3" && !r.deleted && r.cid == r3.cid)
    );
    assert!(
        diff.iter()
            .any(|r| r.rkey == "r2" && r.deleted && r.cid == r2.cid)
    );
}

#[test]
fn manifest_diff_is_empty_when_records_are_unchanged() {
    let rec = ProvenanceRecord {
        collection: "app.bsky.feed.post".to_string(),
        rkey: "same".to_string(),
        cid: Cid::for_bytes(b"same"),
        deleted: false,
    };
    let m1 = sample_manifest("3k01", vec![rec.clone()]);
    let m2 = sample_manifest("3k02", vec![rec]);
    assert!(m1.diff(&m2).is_empty());
}
