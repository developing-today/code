//! Integration contract tests for `id_store::default_home_store` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::default_home_store::{
    DEFAULT_HOME_SCHEMA_VERSION, DEFAULT_HOME_STORE_FILE_NAME, JournalOp, JournalRecord, QotdQuote,
    ScopedHashRecord, StreamEntry,
};

#[test]
fn constants_and_journal_op_tags_are_stable() {
    assert_eq!(DEFAULT_HOME_STORE_FILE_NAME, ".default-home.redb");
    assert_eq!(DEFAULT_HOME_SCHEMA_VERSION, 1);

    let pairs = [
        (JournalOp::SeedInitial, "seed_initial"),
        (JournalOp::AddQotd, "add_qotd"),
        (JournalOp::AppendStream, "append_stream"),
        (JournalOp::UpsertSession, "upsert_session"),
        (JournalOp::PutScopedHash, "put_scoped_hash"),
        (JournalOp::PinTofu, "pin_tofu"),
        (JournalOp::RevokeCap, "revoke_cap"),
        (JournalOp::PutRecoEdge, "put_reco_edge"),
        (JournalOp::SaveRouteState, "save_route_state"),
        (JournalOp::DeleteRouteState, "delete_route_state"),
    ];
    for (op, expected) in pairs {
        assert_eq!(op.tag(), expected);
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(json, format!("\"{expected}\""));
        let decoded: JournalOp = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, op);
    }
}

#[test]
fn record_structs_json_roundtrip() {
    let quote = QotdQuote {
        id: String::from("q1"),
        author: String::from("alice"),
        text: String::from("simplicity scales"),
    };
    let q_back: QotdQuote = serde_json::from_str(&serde_json::to_string(&quote).unwrap()).unwrap();
    assert_eq!(q_back, quote);

    let entry = StreamEntry {
        id: String::from("s1"),
        kind: String::from("note"),
        author: String::from("alice"),
        body: String::from("hello"),
        reply_to: None,
        app_id: None,
        result_kind: None,
        outcome: None,
        app_result: None,
    };
    let e_back: StreamEntry =
        serde_json::from_str(&serde_json::to_string(&entry).unwrap()).unwrap();
    assert_eq!(e_back, entry);

    let scoped = ScopedHashRecord {
        scope_id: String::from("scope-1"),
        alias: String::from("home"),
        content: String::from("abc123"),
    };
    let s_back: ScopedHashRecord =
        serde_json::from_str(&serde_json::to_string(&scoped).unwrap()).unwrap();
    assert_eq!(s_back, scoped);

    let rec = JournalRecord {
        seq: 1,
        prev_hash: [0u8; 32],
        record_hash: [1u8; 32],
        payload_hash: [2u8; 32],
        op: JournalOp::AddQotd,
    };
    let r_back: JournalRecord =
        serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
    assert_eq!(r_back, rec);
}
