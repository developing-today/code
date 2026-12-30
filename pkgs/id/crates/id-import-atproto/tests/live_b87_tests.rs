#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::apply::{MemoryRecordStore, RecordStore, value_to_json};
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;
use id_import_atproto::live::{
    LiveEventKind, LiveFollow, LiveOpAction, jetstream_url, parse_jetstream_event,
    subscribe_repos_url,
};

#[test]
fn parse_and_apply_jetstream_create_and_delete_events() {
    let did = "did:plc:liveb87";
    let record = Value::Map(vec![
        (
            "$type".to_string(),
            Value::Text("app.bsky.feed.post".to_string()),
        ),
        (
            "text".to_string(),
            Value::Text("hello jetstream".to_string()),
        ),
    ]);
    let bytes = record.encode_canonical().unwrap();
    let cid = Cid::for_bytes(&bytes);

    let create_msg = serde_json::to_vec(&serde_json::json!({
        "did": did,
        "time_us": 1_700_000_000_000_001_i64,
        "kind": "commit",
        "commit": {
            "rev": "3k01",
            "operation": "create",
            "collection": "app.bsky.feed.post",
            "rkey": "rec1",
            "cid": cid.to_string(),
            "record": value_to_json(&record),
        }
    }))
    .unwrap();

    let event = parse_jetstream_event(&create_msg).unwrap();
    assert_eq!(event.kind, LiveEventKind::Commit);
    assert_eq!(event.ops.len(), 1);
    assert_eq!(event.ops[0].action, LiveOpAction::Create);

    let mut store = MemoryRecordStore::new();
    let mut follow = LiveFollow::new(did, None, None);
    let report = follow.apply_event(&mut store, &event).unwrap();
    assert_eq!(report.put, 1);
    assert_eq!(report.deleted, 0);
    assert!(!report.filtered);
    assert!(
        store
            .get_record(did, "app.bsky.feed.post", "rec1")
            .unwrap()
            .is_some()
    );

    let delete_msg = serde_json::to_vec(&serde_json::json!({
        "did": did,
        "time_us": 1_700_000_000_000_002_i64,
        "kind": "commit",
        "commit": {
            "rev": "3k02",
            "operation": "delete",
            "collection": "app.bsky.feed.post",
            "rkey": "rec1",
        }
    }))
    .unwrap();
    let del_event = parse_jetstream_event(&delete_msg).unwrap();
    let del_report = follow.apply_event(&mut store, &del_event).unwrap();
    assert_eq!(del_report.deleted, 1);
    assert!(
        store
            .get_record(did, "app.bsky.feed.post", "rec1")
            .unwrap()
            .is_none()
    );
}

#[test]
fn live_follow_filters_unrelated_dids() {
    let msg = serde_json::to_vec(&serde_json::json!({
        "did": "did:plc:someoneelse",
        "time_us": 1_700_000_000_000_010_i64,
        "kind": "commit",
        "commit": {
            "rev": "3k01",
            "operation": "delete",
            "collection": "app.bsky.feed.post",
            "rkey": "rec1",
        }
    }))
    .unwrap();
    let event = parse_jetstream_event(&msg).unwrap();
    let mut store = MemoryRecordStore::new();
    let mut follow = LiveFollow::new("did:plc:target", None, None);
    let report = follow.apply_event(&mut store, &event).unwrap();
    assert!(report.filtered);
    assert_eq!(report.put, 0);
    assert_eq!(report.deleted, 0);
}

#[test]
fn relay_and_jetstream_urls_include_cursor_and_wanted_dids() {
    let sub = subscribe_repos_url("wss://relay.example.com", Some(42), &["did:plc:a"]);
    assert!(sub.contains("cursor=42"));

    let jet = jetstream_url("wss://jetstream.example.com", Some(99), &["did:plc:a"]);
    assert!(jet.contains("cursor=99"));
    assert!(jet.contains("wantedDids="));
}
