//! Integration contract tests for `id_android_remote::file_read`.
//!
//! Refs #32203

use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadAsk, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES,
    MAX_PATH_NAMES, REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO,
    REFUSAL_MALFORMED, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED, REFUSAL_TOO_LARGE,
    path_names,
};
use serde_json::json;

fn req(nonce: &str, path: &str, deadline_ms: u64) -> serde_json::Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "args": { "path": path },
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn path_names_normalizes_relative_segments_and_rejects_traversal() {
    assert_eq!(
        path_names("docs/./notes//readme.md"),
        Ok(vec![
            "docs".to_owned(),
            "notes".to_owned(),
            "readme.md".to_owned()
        ])
    );
    let ask = FileReadAsk {
        nonce: "n1".to_owned(),
        names: vec!["a".to_owned(), "b.txt".to_owned()],
    };
    assert_eq!(ask.path(), "a/b.txt");

    for bad in ["", ".", "./", "/abs", "a/../b", "a\\b", "a\0b"] {
        assert_eq!(path_names(bad), Err(REFUSAL_INVALID_PATH), "path={bad:?}");
    }
    let too_deep = vec!["d"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));
}

#[test]
fn provider_enforces_grant_revoke_busy_and_malformed_guards() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    // Malformed request (empty nonce).
    assert_eq!(
        provider.request(&req("", "a.txt", 1_000), 10),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "", "ok": false, "error": REFUSAL_MALFORMED
        }))
    );

    // Not granted yet.
    assert_eq!(
        provider.request(&req("n1", "a.txt", 1_000), 10),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "n1", "ok": false, "error": REFUSAL_NOT_GRANTED
        }))
    );

    // Zero deadline expires immediately.
    assert_eq!(
        provider.request(&req("n2", "a.txt", 0), 10),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "n2", "ok": false, "error": REFUSAL_EXPIRED
        }))
    );

    // Grant, accept one read, reject second as busy.
    provider.set_allowed(true);
    assert!(provider.allowed());
    assert!(matches!(
        provider.request(&req("n3", "a.txt", 5_000), 100),
        FileReadStep::Read(_)
    ));
    assert_eq!(
        provider.request(&req("n4", "b.txt", 5_000), 101),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "n4", "ok": false, "error": REFUSAL_BUSY
        }))
    );

    // Cancel open read reports revoked.
    assert_eq!(
        provider.cancel_open(),
        Some(json!({
            "type": "provider_reply", "nonce": "n3", "ok": false, "error": REFUSAL_REVOKED
        }))
    );

    // Stopping after granting reports revoked.
    provider.set_allowed(false);
    assert_eq!(
        provider.request(&req("n5", "a.txt", 5_000), 200),
        FileReadStep::Reply(json!({
            "type": "provider_reply", "nonce": "n5", "ok": false, "error": REFUSAL_REVOKED
        }))
    );
}

#[test]
fn complete_encodes_hex_caps_size_maps_unknown_refusals_and_expires() {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    // Success encodes lowercase hex.
    assert!(matches!(
        provider.request(&req("ok1", "f.bin", 1_000), 10),
        FileReadStep::Read(_)
    ));
    assert_eq!(
        provider.complete("ok1", Ok(vec![0x0a, 0xff]), 50),
        Some(json!({
            "type": "provider_reply", "nonce": "ok1", "ok": true, "result_hex": "0aff"
        }))
    );

    // Oversized file refused whole.
    assert!(matches!(
        provider.request(&req("big", "f.bin", 1_000), 100),
        FileReadStep::Read(_)
    ));
    assert_eq!(
        provider.complete("big", Ok(vec![0_u8; MAX_FILE_READ_BYTES + 1]), 110),
        Some(json!({
            "type": "provider_reply", "nonce": "big", "ok": false, "error": REFUSAL_TOO_LARGE
        }))
    );

    // Known refusal preserved; unknown refusal mapped to REFUSAL_IO.
    assert!(matches!(
        provider.request(&req("nf", "f.bin", 1_000), 200),
        FileReadStep::Read(_)
    ));
    assert_eq!(
        provider.complete("nf", Err(REFUSAL_NOT_FOUND.to_owned()), 210),
        Some(json!({
            "type": "provider_reply", "nonce": "nf", "ok": false, "error": REFUSAL_NOT_FOUND
        }))
    );
    assert!(matches!(
        provider.request(&req("unk", "f.bin", 1_000), 300),
        FileReadStep::Read(_)
    ));
    assert_eq!(
        provider.complete("unk", Err("arbitrary_error".to_owned()), 310),
        Some(json!({
            "type": "provider_reply", "nonce": "unk", "ok": false, "error": REFUSAL_IO
        }))
    );

    // Expire triggers strictly after deadline.
    assert!(matches!(
        provider.request(&req("exp", "f.bin", 100), 400),
        FileReadStep::Read(_)
    ));
    assert_eq!(provider.expire(500), None);
    assert_eq!(
        provider.expire(501),
        Some(json!({
            "type": "provider_reply", "nonce": "exp", "ok": false, "error": REFUSAL_EXPIRED
        }))
    );
}
