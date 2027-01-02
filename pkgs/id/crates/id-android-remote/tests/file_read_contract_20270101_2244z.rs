//! Integration contract tests for `id_android_remote::file_read` (Refs #32203).
//!
//! Covers safe relative path parsing, grant/revoke lifecycle, single open read
//! busy gating, deadline expiration, size limits, and stable refusal codes.

use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadAsk, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES,
    MAX_PATH_NAMES, REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO,
    REFUSAL_MALFORMED, REFUSAL_NOT_A_FILE, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED,
    REFUSAL_TOO_LARGE, path_names,
};
use serde_json::{Value, json};

fn make_request(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "args": { "path": path },
        "deadline_ms": deadline_ms,
    })
}

fn refusal_code(step: FileReadStep) -> Option<String> {
    match step {
        FileReadStep::Reply(reply) => reply["error"].as_str().map(str::to_owned),
        FileReadStep::Read(_) => None,
    }
}

fn accepted_ask(step: FileReadStep) -> Option<FileReadAsk> {
    match step {
        FileReadStep::Read(ask) => Some(ask),
        FileReadStep::Reply(_) => None,
    }
}

#[test]
fn path_names_accepts_clean_relative_paths_and_rejects_traversal() {
    let ok = path_names("notes/2027/summary.md");
    assert_eq!(
        ok,
        Ok(vec![
            "notes".to_owned(),
            "2027".to_owned(),
            "summary.md".to_owned(),
        ])
    );
    assert_eq!(
        path_names("./sub//file.txt"),
        Ok(vec!["sub".to_owned(), "file.txt".to_owned()])
    );

    for invalid in [
        "",
        ".",
        "..",
        "../secret",
        "a/../b",
        "/etc/passwd",
        "a\\b",
        "a\0b",
    ] {
        assert_eq!(path_names(invalid), Err(REFUSAL_INVALID_PATH));
    }

    let exact_limit = vec!["d"; MAX_PATH_NAMES].join("/");
    assert_eq!(
        path_names(&exact_limit).map(|v| v.len()),
        Ok(MAX_PATH_NAMES)
    );
    let over_limit = vec!["d"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&over_limit), Err(REFUSAL_INVALID_PATH));
}

#[test]
fn malformed_and_zero_deadline_requests_fail_closed() {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    let missing_nonce = json!({
        "type": "provider_request",
        "provider": CLIENT_FILE_READ,
        "args": { "path": "a.txt" },
        "deadline_ms": 1_000,
    });
    assert_eq!(
        refusal_code(provider.request(&missing_nonce, 0)).as_deref(),
        Some(REFUSAL_MALFORMED)
    );

    let wrong_provider = json!({
        "type": "provider_request",
        "nonce": "n-wrong",
        "provider": "client.notify",
        "args": { "path": "a.txt" },
        "deadline_ms": 1_000,
    });
    assert_eq!(
        refusal_code(provider.request(&wrong_provider, 0)).as_deref(),
        Some(REFUSAL_MALFORMED)
    );

    assert_eq!(
        refusal_code(provider.request(&make_request("n-zero", "a.txt", 0), 0)).as_deref(),
        Some(REFUSAL_EXPIRED)
    );
}

#[test]
fn grant_revoke_and_cancel_open_lifecycle_use_stable_codes() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());
    assert_eq!(
        refusal_code(provider.request(&make_request("n1", "doc.txt", 5_000), 10)).as_deref(),
        Some(REFUSAL_NOT_GRANTED)
    );

    provider.set_allowed(true);
    assert!(provider.allowed());
    let ask = accepted_ask(provider.request(&make_request("n2", "dir/doc.txt", 5_000), 10));
    assert_eq!(
        ask.as_ref().map(FileReadAsk::path).as_deref(),
        Some("dir/doc.txt")
    );

    assert_eq!(
        refusal_code(provider.request(&make_request("n3", "other.txt", 5_000), 11)).as_deref(),
        Some(REFUSAL_BUSY)
    );

    let cancelled = provider.cancel_open();
    assert_eq!(
        cancelled.as_ref().and_then(|v| v["error"].as_str()),
        Some(REFUSAL_REVOKED)
    );

    assert!(accepted_ask(provider.request(&make_request("n4", "doc.txt", 5_000), 12)).is_some());
    provider.set_allowed(false);
    assert!(!provider.allowed());
    assert_eq!(provider.complete("n4", Ok(b"late".to_vec()), 13), None);
    assert_eq!(
        refusal_code(provider.request(&make_request("n5", "doc.txt", 5_000), 14)).as_deref(),
        Some(REFUSAL_REVOKED)
    );
}

#[test]
fn complete_and_expire_enforce_size_deadline_and_known_refusal_allowlist() {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    assert!(accepted_ask(provider.request(&make_request("n-ok", "hi.txt", 100), 0)).is_some());
    let ok_reply = provider.complete("n-ok", Ok(b"hi".to_vec()), 50);
    assert_eq!(
        ok_reply,
        Some(json!({
            "type": "provider_reply",
            "nonce": "n-ok",
            "ok": true,
            "result_hex": "6869",
        }))
    );

    assert!(accepted_ask(provider.request(&make_request("n-big", "big.bin", 100), 0)).is_some());
    let too_large = provider.complete("n-big", Ok(vec![0_u8; MAX_FILE_READ_BYTES + 1]), 10);
    assert_eq!(
        too_large.as_ref().and_then(|v| v["error"].as_str()),
        Some(REFUSAL_TOO_LARGE)
    );

    for (raw, expected) in [
        (REFUSAL_NOT_FOUND, REFUSAL_NOT_FOUND),
        (REFUSAL_NOT_A_FILE, REFUSAL_NOT_A_FILE),
        ("unexpected_custom_error", REFUSAL_IO),
    ] {
        assert!(accepted_ask(provider.request(&make_request("n-err", "x.txt", 100), 0)).is_some());
        let reply = provider.complete("n-err", Err(raw.to_owned()), 5);
        assert_eq!(
            reply.as_ref().and_then(|v| v["error"].as_str()),
            Some(expected)
        );
    }

    assert!(accepted_ask(provider.request(&make_request("n-exp", "slow.txt", 100), 0)).is_some());
    assert_eq!(provider.expire(100), None);
    let expired = provider.expire(101);
    assert_eq!(
        expired.as_ref().and_then(|v| v["error"].as_str()),
        Some(REFUSAL_EXPIRED)
    );
}
