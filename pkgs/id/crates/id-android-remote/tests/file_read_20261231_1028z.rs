//! Integration tests for `id_android_remote::file_read` path validation,
//! single-open-read concurrency, timeout/revocation handling, and refusal codes.
//!
//! Refs #32203.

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
        "args": {"path": path},
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn path_names_normalizes_relative_segments_and_rejects_traversal() {
    assert_eq!(
        path_names("docs/./readme.md"),
        Ok(vec!["docs".to_owned(), "readme.md".to_owned()])
    );
    assert_eq!(
        path_names("a//b/./c"),
        Ok(vec!["a".to_owned(), "b".to_owned(), "c".to_owned()])
    );

    let max_depth = vec!["dir"; MAX_PATH_NAMES].join("/");
    assert!(path_names(&max_depth).is_ok());
    let too_deep = vec!["dir"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));

    for invalid in [
        "",
        ".",
        "./.",
        "/abs/path",
        "../up",
        "a/../b",
        "a\\b",
        "a\0b",
    ] {
        assert_eq!(path_names(invalid), Err(REFUSAL_INVALID_PATH));
    }
}

#[test]
fn provider_enforces_grant_lifecycle_busy_guard_and_hex_encoding() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    // Before grant: REFUSAL_NOT_GRANTED.
    assert_eq!(
        provider.request(&make_request("n1", "a.txt", 1_000), 100),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "n1", "ok": false, "error": REFUSAL_NOT_GRANTED
        }))
    );

    provider.set_allowed(true);
    assert!(provider.allowed());

    let step = provider.request(&make_request("n2", "sub/file.bin", 1_000), 100);
    assert_eq!(
        step,
        FileReadStep::Read(FileReadAsk {
            nonce: "n2".to_owned(),
            names: vec!["sub".to_owned(), "file.bin".to_owned()],
        })
    );
    if let FileReadStep::Read(ask) = step {
        assert_eq!(ask.path(), "sub/file.bin");
    }

    // Second request while n2 is open is refused as busy.
    assert_eq!(
        provider.request(&make_request("n3", "other.txt", 1_000), 150),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "n3", "ok": false, "error": REFUSAL_BUSY
        }))
    );

    // Mismatched nonce returns None without closing n2.
    assert_eq!(provider.complete("wrong", Ok(vec![0xab]), 200), None);

    // Completing n2 at exact deadline succeeds and encodes lowercase hex.
    assert_eq!(
        provider.complete("n2", Ok(vec![0x00, 0x0f, 0xab, 0xff]), 1_100),
        Some(json!({
            "type": "provider_reply", "nonce": "n2", "ok": true, "result_hex": "000fabff"
        }))
    );

    // Revoking after grant produces REFUSAL_REVOKED and drops late completions.
    let _ = provider.request(&make_request("n4", "x.txt", 500), 2_000);
    let cancelled = provider.cancel_open();
    assert_eq!(
        cancelled,
        Some(json!({
            "type": "provider_reply", "nonce": "n4", "ok": false, "error": REFUSAL_REVOKED
        }))
    );
    provider.set_allowed(false);
    assert!(!provider.allowed());
    assert_eq!(
        provider.request(&make_request("n5", "x.txt", 500), 2_100),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "n5", "ok": false, "error": REFUSAL_REVOKED
        }))
    );
}

#[test]
fn provider_maps_malformed_oversized_expired_and_app_refusal_codes() {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    // Malformed provider name or empty nonce.
    let wrong_provider = json!({
        "type": "provider_request", "nonce": "m1", "provider": "client.notify",
        "args": {"path": "a.txt"}, "deadline_ms": 1_000
    });
    assert_eq!(
        provider.request(&wrong_provider, 0),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "m1", "ok": false, "error": REFUSAL_MALFORMED
        }))
    );

    // Zero deadline is immediately expired.
    assert_eq!(
        provider.request(&make_request("m2", "a.txt", 0), 0),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "m2", "ok": false, "error": REFUSAL_EXPIRED
        }))
    );

    // Exact MAX_FILE_READ_BYTES succeeds; +1 byte returns REFUSAL_TOO_LARGE.
    let _ = provider.request(&make_request("m3", "exact", 1_000), 0);
    let exact_reply = provider.complete("m3", Ok(vec![0xaa; MAX_FILE_READ_BYTES]), 10);
    assert!(exact_reply.is_some());
    if let Some(reply) = exact_reply {
        assert_eq!(reply["ok"], true);
    }

    let _ = provider.request(&make_request("m4", "over", 1_000), 0);
    assert_eq!(
        provider.complete("m4", Ok(vec![0xaa; MAX_FILE_READ_BYTES + 1]), 10),
        Some(json!({
            "type": "provider_reply", "nonce": "m4", "ok": false, "error": REFUSAL_TOO_LARGE
        }))
    );

    // Known app refusal codes pass through; unknown app errors map to REFUSAL_IO.
    for code in [
        REFUSAL_NOT_FOUND,
        REFUSAL_NOT_A_FILE,
        REFUSAL_IO,
        REFUSAL_TOO_LARGE,
    ] {
        let _ = provider.request(&make_request("k1", "f", 1_000), 0);
        assert_eq!(
            provider.complete("k1", Err(code.to_owned()), 10),
            Some(json!({
                "type": "provider_reply", "nonce": "k1", "ok": false, "error": code
            }))
        );
    }
    let _ = provider.request(&make_request("u1", "f", 1_000), 0);
    assert_eq!(
        provider.complete("u1", Err("unrecognized_android_error".to_owned()), 10),
        Some(json!({
            "type": "provider_reply", "nonce": "u1", "ok": false, "error": REFUSAL_IO
        }))
    );

    // Timeout expiry triggers strictly after deadline_at_ms.
    let _ = provider.request(&make_request("t1", "slow", 500), 1_000);
    assert_eq!(provider.expire(1_500), None);
    assert_eq!(
        provider.expire(1_501),
        Some(json!({
            "type": "provider_reply", "nonce": "t1", "ok": false, "error": REFUSAL_EXPIRED
        }))
    );
}
