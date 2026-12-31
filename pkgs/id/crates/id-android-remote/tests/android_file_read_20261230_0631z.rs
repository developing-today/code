//! Integration regression tests for `id_android_remote::file_read` (#32203).
//!
//! Verifies `path_names` traversal and component-count guards, `FileReadProvider`
//! grant/revocation, single-open-read busy enforcement, deadline expiry,
//! `MAX_FILE_READ_BYTES` payload cap, hex encoding, and unknown app-refusal
//! normalization to `file_read_io`.

use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES, MAX_PATH_NAMES,
    REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO, REFUSAL_MALFORMED,
    REFUSAL_NOT_A_FILE, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED, REFUSAL_TOO_LARGE,
    path_names,
};
use serde_json::{Value, json};

fn read_req(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "args": {"path": path},
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn path_names_blocks_traversal_separators_and_depth_overflow() {
    assert_eq!(path_names(""), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("/etc/passwd"), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("a\\b"), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("a\0b"), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("../secret"), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("dir/../secret"), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("././"), Err(REFUSAL_INVALID_PATH));

    // Empty and `.` segments are normalized out.
    assert_eq!(
        path_names("./notes//today.md"),
        Ok(vec![String::from("notes"), String::from("today.md")])
    );

    // Exact MAX_PATH_NAMES passes; MAX_PATH_NAMES + 1 fails.
    let exact = vec!["a"; MAX_PATH_NAMES].join("/");
    let too_deep = vec!["a"; MAX_PATH_NAMES + 1].join("/");
    assert!(path_names(&exact).is_ok());
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));
}

#[test]
fn provider_enforces_grant_busy_completion_size_cap_and_refusal_sanitization() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    // Malformed provider name and zero deadline fail closed.
    if let FileReadStep::Reply(reply) = provider.request(
        &json!({"type": "provider_request", "nonce": "m1", "provider": "other", "deadline_ms": 100}),
        10,
    ) {
        assert_eq!(reply["error"], REFUSAL_MALFORMED);
    } else {
        assert!(false, "expected malformed reply");
    }

    if let FileReadStep::Reply(reply) = provider.request(&read_req("e1", "a.txt", 0), 10) {
        assert_eq!(reply["error"], REFUSAL_EXPIRED);
    } else {
        assert!(false, "expected expired reply");
    }

    // Not granted before user picks a folder.
    if let FileReadStep::Reply(reply) = provider.request(&read_req("g1", "a.txt", 500), 10) {
        assert_eq!(reply["error"], REFUSAL_NOT_GRANTED);
    } else {
        assert!(false, "expected not_granted reply");
    }

    provider.set_allowed(true);
    assert!(provider.allowed());

    // First read opens cleanly; concurrent second read is refused as busy.
    if let FileReadStep::Read(ask) = provider.request(&read_req("r1", "dir/note.txt", 500), 1_000) {
        assert_eq!(ask.nonce, "r1");
        assert_eq!(ask.path(), "dir/note.txt");
    } else {
        assert!(false, "expected FileReadStep::Read");
    }

    if let FileReadStep::Reply(busy) = provider.request(&read_req("r2", "other.txt", 500), 1_050) {
        assert_eq!(busy["error"], REFUSAL_BUSY);
    } else {
        assert!(false, "expected busy reply");
    }

    // Mismatched nonce completion returns None without closing open read.
    assert!(provider.complete("wrong", Ok(vec![1, 2]), 1_100).is_none());

    // Completing with valid bytes returns lowercase hex payload.
    let done = provider.complete("r1", Ok(vec![0x0a, 0xbc]), 1_100);
    assert!(done.is_some());
    if let Some(reply) = done {
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["result_hex"], "0abc");
    }

    // Oversized file (> MAX_FILE_READ_BYTES) is refused whole.
    let _ = provider.request(&read_req("r3", "big.bin", 500), 2_000);
    let too_big = provider.complete("r3", Ok(vec![0_u8; MAX_FILE_READ_BYTES + 1]), 2_100);
    if let Some(reply) = too_big {
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"], REFUSAL_TOO_LARGE);
    } else {
        assert!(false, "expected too_large reply");
    }

    // Known app refusal passes through; unknown refusal normalizes to file_read_io.
    let _ = provider.request(&read_req("r4", "missing.txt", 500), 3_000);
    if let Some(reply) = provider.complete("r4", Err(String::from(REFUSAL_NOT_FOUND)), 3_100) {
        assert_eq!(reply["error"], REFUSAL_NOT_FOUND);
    }
    let _ = provider.request(&read_req("r5", "dir", 500), 3_200);
    if let Some(reply) = provider.complete("r5", Err(String::from(REFUSAL_NOT_A_FILE)), 3_300) {
        assert_eq!(reply["error"], REFUSAL_NOT_A_FILE);
    }
    let _ = provider.request(&read_req("r6", "weird", 500), 3_400);
    if let Some(reply) = provider.complete("r6", Err(String::from("custom_internal_err")), 3_500) {
        assert_eq!(reply["error"], REFUSAL_IO);
    }
}

#[test]
fn expire_and_cancel_open_handle_deadlines_and_revocation() {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    let _ = provider.request(&read_req("t1", "slow.txt", 200), 1_000);
    assert!(provider.expire(1_200).is_none());
    let timed_out = provider.expire(1_201);
    assert!(timed_out.is_some());
    if let Some(reply) = timed_out {
        assert_eq!(reply["nonce"], "t1");
        assert_eq!(reply["error"], REFUSAL_EXPIRED);
    }

    let _ = provider.request(&read_req("c1", "cancel.txt", 500), 2_000);
    provider.set_allowed(false);
    // Late completion after revocation returns None; cancel_open emits revoked.
    assert!(provider.complete("c1", Ok(vec![1]), 2_050).is_none());
    let canceled = provider.cancel_open();
    assert!(canceled.is_some());
    if let Some(reply) = canceled {
        assert_eq!(reply["nonce"], "c1");
        assert_eq!(reply["error"], REFUSAL_REVOKED);
    }
    assert!(provider.cancel_open().is_none());

    // Subsequent requests read as revoked.
    if let FileReadStep::Reply(reply) = provider.request(&read_req("c2", "a.txt", 500), 2_100) {
        assert_eq!(reply["error"], REFUSAL_REVOKED);
    } else {
        assert!(false, "expected revoked reply");
    }
}
