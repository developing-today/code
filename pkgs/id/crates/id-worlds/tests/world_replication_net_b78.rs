//! Integration contract tests for `id_worlds::world_replication_net` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world_replication_net::{
    REPLICA_FRAME_TIMEOUT, REPLICATION_ALPN, ReplicationRequest,
};

#[test]
fn replication_constants_and_request_debug_redaction() {
    assert_eq!(REPLICATION_ALPN, b"/id-world-replication/1");
    assert_eq!(REPLICA_FRAME_TIMEOUT.as_secs(), 30);

    let raw = r#"{
        "world": "world-b78",
        "admin_token": "super-secret-token-value",
        "session_nonce": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]
    }"#;
    let req: ReplicationRequest = serde_json::from_str(raw).unwrap();
    assert_eq!(req.world.as_deref(), Some("world-b78"));
    assert_eq!(req.admin_token, "super-secret-token-value");
    assert_eq!(req.session_nonce[0], 1);
    assert_eq!(req.session_nonce[15], 16);

    // Custom Debug impl must not leak admin_token.
    let dbg = format!("{req:?}");
    assert!(!dbg.contains("super-secret-token-value"));
}
