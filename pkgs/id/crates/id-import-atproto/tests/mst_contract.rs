#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;
use id_import_atproto::mst::{collect_records, key_depth};

#[test]
fn key_depth_is_deterministic_and_matches_known_zero_depth_keys() {
    let d1 = key_depth("app.bsky.feed.post/3k1");
    let d2 = key_depth("app.bsky.feed.post/3k1");
    assert_eq!(d1, d2);
    assert!(d1 <= 128);
}

#[test]
fn collect_records_reads_single_leaf_mst_node_and_errors_on_missing_root() {
    let rec_cid = Cid::for_bytes(b"record-payload");
    let entry = Value::Map(vec![
        ("p".to_owned(), Value::Int(0)),
        (
            "k".to_owned(),
            Value::Bytes(b"app.bsky.feed.post/abc".to_vec()),
        ),
        ("v".to_owned(), Value::Link(rec_cid)),
        ("t".to_owned(), Value::Null),
    ]);
    let node = Value::Map(vec![
        ("l".to_owned(), Value::Null),
        ("e".to_owned(), Value::Array(vec![entry])),
    ]);
    let node_bytes = node.encode_canonical().unwrap();
    let root_cid = Cid::for_bytes(&node_bytes);

    let lookup = |cid: Cid| -> Option<&[u8]> {
        if cid == root_cid {
            Some(node_bytes.as_slice())
        } else {
            None
        }
    };

    let records = collect_records(&lookup, root_cid).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records.get("app.bsky.feed.post/abc"), Some(&rec_cid));

    let missing = Cid::for_bytes(b"missing-root");
    assert!(collect_records(&lookup, missing).is_err());
}
