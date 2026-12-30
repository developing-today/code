#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::apply::{MemoryRecordStore, RecordStore};
use id_import_atproto::live::{
    LiveEventKind, LiveFollow, LiveOpAction, jetstream_url, parse_jetstream_event,
    subscribe_repos_url,
};

#[test]
fn subscription_url_builders_format_cursor_and_wanted_dids() {
    let firehose = subscribe_repos_url("wss://bsky.network", Some(1234), &["did:plc:alice"]);
    assert!(firehose.contains("com.atproto.sync.subscribeRepos"));
    assert!(firehose.contains("cursor=1234"));

    let js = jetstream_url(
        "wss://jetstream2.us-east.bsky.network",
        Some(99),
        &["did:plc:alice"],
    );
    assert!(js.contains("cursor=99"));
    assert!(js.contains("wantedDids="));
}

#[test]
fn parse_jetstream_event_and_live_follow_apply_create_and_dedupe() {
    // The follow now verifies the op: the record's canonical CBOR must
    // hash to the op CID (live.rs apply path), so the event carries the
    // CID of the record it carries.
    let record_value =
        id_import_atproto::cbor::Value::from_json(&serde_json::json!({"text": "live hello"}))
            .unwrap();
    let cid = id_import_atproto::cid::Cid::for_bytes(&record_value.encode_canonical().unwrap());
    let msg = format!(
        r#"{{
        "did": "did:plc:alice",
        "time_us": 1700000000,
        "kind": "commit",
        "commit": {{
            "rev": "3k2a",
            "operation": "create",
            "collection": "app.bsky.feed.post",
            "rkey": "post1",
            "cid": "{cid}",
            "record": {{"text": "live hello"}}
        }}
    }}"#
    );
    let msg = msg.as_bytes();

    let ev = parse_jetstream_event(msg).unwrap();
    assert_eq!(ev.kind, LiveEventKind::Commit);
    assert_eq!(ev.did.as_deref(), Some("did:plc:alice"));
    assert_eq!(ev.ops.len(), 1);
    assert_eq!(ev.ops[0].action, LiveOpAction::Create);

    let mut follow = LiveFollow::new("did:plc:alice", None, None);
    let mut store = MemoryRecordStore::new();
    let first = follow.apply_event(&mut store, &ev).unwrap();
    assert_eq!(first.put, 1);
    assert!(!first.duplicate);
    assert!(!first.filtered);
    assert_eq!(store.list_records("did:plc:alice").unwrap().len(), 1);

    let second = follow.apply_event(&mut store, &ev).unwrap();
    assert!(second.duplicate);
    assert_eq!(second.put, 0);
}
